use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::super::source::{CameraSource, DeviceInfo, Format};
use super::state::{Command, RESTART_SETTLE, SETTLE_POLL, Shared, publish, release, state};
use super::status::{FailureKind, Inference, Notify, Setup, Signal, State};

pub(super) struct Owner {
    pub(super) shared: Arc<Mutex<Shared>>,
    pub(super) commands: mpsc::Sender<Command>,
    pub(super) done: Mutex<mpsc::Receiver<()>>,
    pub(super) thread: Mutex<Option<JoinHandle<()>>>,
    pub(super) unresponsive_after: Duration,
    pub(super) shutdown_wait: Duration,
}

pub(super) fn run_owner(
    mut camera: impl CameraSource,
    mut setup: Setup,
    commands: mpsc::Receiver<Command>,
    shared: Arc<Mutex<Shared>>,
    notify: Notify,
) {
    let mut inference: Option<Box<dyn Inference>> = None;
    let mut active: Option<(u64, DeviceInfo, Format)> = None;
    let mut measurement: Option<(Instant, u64)> = None;
    let mut last_close: Option<Instant> = None;
    loop {
        let command = if active.is_some() {
            match commands.try_recv() {
                Ok(command) => Some(command),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Command::Shutdown),
            }
        } else {
            Some(commands.recv().unwrap_or(Command::Shutdown))
        };
        if let Some(command) = command {
            match command {
                Command::ListDevices(reply) => {
                    let _ = reply.send(camera.list_devices());
                }
                Command::ListModes { index, reply } => {
                    let _ = reply.send(camera.list_modes(index));
                }
                Command::Shutdown => {
                    let generation = shared.lock().unwrap().generation;
                    release(
                        &mut camera,
                        &mut inference,
                        &shared,
                        generation,
                        &mut last_close,
                        &notify,
                    );
                    return;
                }
                Command::Stop { generation } => {
                    release(
                        &mut camera,
                        &mut inference,
                        &shared,
                        generation,
                        &mut last_close,
                        &notify,
                    );
                    active = None;
                    measurement = None;
                }
                Command::Reload { reply } => {
                    // Rebuild inference in place: the camera stream keeps running
                    // and a failed setup leaves the previous model loaded.
                    let Some((generation, device, format)) =
                        active.as_ref().map(|(generation, device, format)| {
                            (*generation, device.clone(), format.clone())
                        })
                    else {
                        let _ = reply.send(Ok(()));
                        continue;
                    };
                    if shared.lock().unwrap().generation != generation {
                        let _ = reply.send(Err("camera stopped before the model loaded".into()));
                        continue;
                    }
                    match setup() {
                        Ok(value) => {
                            inference = Some(value);
                            let provider = inference.as_ref().unwrap().provider().into();
                            state(
                                &shared,
                                generation,
                                State::Running {
                                    device,
                                    format,
                                    measured_fps: None,
                                    provider,
                                },
                                &notify,
                            );
                            let _ = reply.send(Ok(()));
                        }
                        Err(message) => {
                            let _ = reply.send(Err(message));
                        }
                    }
                }
                Command::Start {
                    generation,
                    request,
                } => {
                    if shared.lock().unwrap().generation != generation {
                        continue;
                    }
                    if active.take().is_some() {
                        release(
                            &mut camera,
                            &mut inference,
                            &shared,
                            generation,
                            &mut last_close,
                            &notify,
                        );
                    }
                    if let Some(closed) = last_close {
                        let deadline = closed + RESTART_SETTLE;
                        // Settle before reopening; a pending Stop/Shutdown wins.
                        while Instant::now() < deadline
                            && shared.lock().unwrap().generation == generation
                        {
                            std::thread::sleep(SETTLE_POLL.min(deadline - Instant::now()));
                        }
                        if shared.lock().unwrap().generation != generation {
                            continue;
                        }
                    }
                    state(&shared, generation, State::Starting, &notify);
                    let (device, format) = match camera.open(request) {
                        Ok(opened) => opened,
                        Err(message) => {
                            crate::diag!("camera: failed to open device: {message}");
                            release(
                                &mut camera,
                                &mut inference,
                                &shared,
                                generation,
                                &mut last_close,
                                &notify,
                            );
                            state(
                                &shared,
                                generation,
                                State::Failed {
                                    kind: FailureKind::OpenFailed,
                                    message,
                                },
                                &notify,
                            );
                            continue;
                        }
                    };
                    match setup() {
                        Ok(value) => inference = Some(value),
                        Err(message) => {
                            release(
                                &mut camera,
                                &mut inference,
                                &shared,
                                generation,
                                &mut last_close,
                                &notify,
                            );
                            state(
                                &shared,
                                generation,
                                State::Failed {
                                    kind: FailureKind::InferenceSetupFailed,
                                    message,
                                },
                                &notify,
                            );
                            continue;
                        }
                    }
                    if shared.lock().unwrap().generation != generation {
                        camera.close();
                        drop(inference.take());
                        continue;
                    }
                    {
                        let mut data = shared.lock().unwrap();
                        data.frame_completed = Some(Instant::now());
                        data.frame_started = None;
                    }
                    state(
                        &shared,
                        generation,
                        State::Running {
                            device: device.clone(),
                            format: format.clone(),
                            measured_fps: None,
                            provider: inference.as_ref().unwrap().provider().into(),
                        },
                        &notify,
                    );
                    notify(Signal::OpenPreview {
                        generation,
                        width: format.width,
                        height: format.height,
                    });
                    active = Some((generation, device, format));
                    measurement = None;
                }
            }
            continue;
        }
        let (generation, device, format) = active.as_ref().unwrap();
        let generation = *generation;
        {
            let mut data = shared.lock().unwrap();
            if data.generation == generation {
                data.frame_started = Some(Instant::now());
            }
        }
        let frame = camera.next_frame();
        {
            let mut data = shared.lock().unwrap();
            if data.generation == generation {
                data.frame_completed = Some(Instant::now());
            }
        }
        let frame = match frame {
            Ok(frame) => frame,
            Err(message) => {
                let kind = if message.to_ascii_uppercase().contains("0XC00D3EA2") {
                    FailureKind::DeviceLost
                } else {
                    FailureKind::ReadError
                };
                release(
                    &mut camera,
                    &mut inference,
                    &shared,
                    generation,
                    &mut last_close,
                    &notify,
                );
                state(
                    &shared,
                    generation,
                    State::Failed { kind, message },
                    &notify,
                );
                active = None;
                continue;
            }
        };
        if shared.lock().unwrap().generation != generation {
            continue;
        }
        let model = inference.as_mut().unwrap();
        let solved = model.run(&frame);
        if let Some((first, count)) = &mut measurement {
            *count += 1;
            if *count == 30 {
                let fps = 29.0
                    / frame
                        .timestamp
                        .duration_since(*first)
                        .as_secs_f64()
                        .max(f64::EPSILON);
                crate::diag!(
                    "camera: measured {fps:.1} fps over first 30 frames (generation {generation})"
                );
                if fps < 10.0 {
                    crate::diag!("camera: warning: measured capture rate is below 10 fps");
                }
                state(
                    &shared,
                    generation,
                    State::Running {
                        device: device.clone(),
                        format: format.clone(),
                        measured_fps: Some(fps),
                        provider: model.provider().into(),
                    },
                    &notify,
                );
            }
        } else {
            measurement = Some((frame.timestamp, 1));
        }
        publish(
            &shared,
            generation,
            frame,
            solved,
            model.provider(),
            &notify,
        );
    }
}
