use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use crate::diag;

use super::super::source::{CameraSource, DeviceInfo, ModeInfo, StartRequest};
use super::owner::{Owner, run_owner};
use super::state::{Command, Shared};
use super::status::{Inference, PreviewFrame, Signal, State, Status, Tracking};

#[derive(Clone)]
pub struct CameraService(pub(super) Arc<Owner>);

impl CameraService {
    pub(crate) fn spawn<C: CameraSource + 'static>(
        camera: impl FnOnce() -> C + Send + 'static,
        setup: impl FnMut() -> Result<Box<dyn Inference>, String> + Send + 'static,
        notify: impl Fn(Signal) + Send + Sync + 'static,
    ) -> Self {
        Self::spawn_with_limits(
            camera,
            setup,
            notify,
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
    }

    pub(super) fn spawn_with_limits<C: CameraSource + 'static>(
        camera: impl FnOnce() -> C + Send + 'static,
        setup: impl FnMut() -> Result<Box<dyn Inference>, String> + Send + 'static,
        notify: impl Fn(Signal) + Send + Sync + 'static,
        unresponsive_after: Duration,
        shutdown_wait: Duration,
    ) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            generation: 0,
            status_generation: 0,
            state: State::Stopped,
            frame_started: None,
            frame_completed: None,
            preview_subscribed: false,
            tracking: None,
            preview: None,
            notification_pending: false,
            shutting_down: false,
            #[cfg(test)]
            history: vec![(0, State::Stopped)],
        }));
        let (commands, rx) = mpsc::channel();
        let (done_tx, done) = mpsc::channel();
        let worker_shared = shared.clone();
        let thread = std::thread::spawn(move || {
            run_owner(
                camera(),
                Box::new(setup),
                rx,
                worker_shared,
                Arc::new(notify),
            );
            let _ = done_tx.send(());
        });
        Self(Arc::new(Owner {
            shared,
            commands,
            done: Mutex::new(done),
            thread: Mutex::new(Some(thread)),
            unresponsive_after,
            shutdown_wait,
        }))
    }

    pub fn list_devices(&self) -> mpsc::Receiver<Result<Vec<DeviceInfo>, String>> {
        let (tx, rx) = mpsc::channel();
        let _ = self.0.commands.send(Command::ListDevices(tx));
        rx
    }

    /// Modes are read on the owner thread, never while a stream is active.
    pub fn list_modes(&self, index: u32) -> mpsc::Receiver<Result<Vec<ModeInfo>, String>> {
        let (tx, rx) = mpsc::channel();
        let _ = self
            .0
            .commands
            .send(Command::ListModes { index, reply: tx });
        rx
    }

    pub fn start(&self, request: StartRequest) -> Result<u64, String> {
        let mut shared = self.0.shared.lock().unwrap();
        if shared.shutting_down {
            return Err("camera service is shutting down".into());
        }
        shared.generation += 1;
        shared.tracking = None;
        shared.preview = None;
        let generation = shared.generation;
        self.0
            .commands
            .send(Command::Start {
                generation,
                request,
            })
            .map_err(|_| "camera owner exited")?;
        Ok(generation)
    }

    /// Rebuild inference from the current model slot without reopening the
    /// camera. The reply reports setup success; the previous model stays on
    /// failure.
    pub fn reload(&self) -> mpsc::Receiver<Result<(), String>> {
        let (tx, rx) = mpsc::channel();
        let _ = self.0.commands.send(Command::Reload { reply: tx });
        rx
    }

    pub fn stop(&self) -> Result<(), String> {
        let mut shared = self.0.shared.lock().unwrap();
        shared.generation += 1;
        let generation = shared.generation;
        self.0
            .commands
            .send(Command::Stop { generation })
            .map_err(|_| "camera owner exited".into())
    }

    pub fn status(&self) -> Status {
        let shared = self.0.shared.lock().unwrap();
        let not_responding = matches!(shared.state, State::Running { .. })
            && shared
                .frame_completed
                .or(shared.frame_started)
                .is_some_and(|last| last.elapsed() >= self.0.unresponsive_after);
        Status {
            generation: shared.status_generation,
            state: shared.state.clone(),
            not_responding,
        }
    }

    /// Read the single handoff slot without waiting for the inference thread.
    /// A busy slot is skipped for this frame; the next render reads it again.
    pub fn tracking(&self) -> Option<Tracking> {
        let Ok(shared) = self.0.shared.try_lock() else {
            return None;
        };
        shared
            .tracking
            .as_ref()
            .filter(|tracking| tracking.generation == shared.generation)
            .cloned()
    }

    pub fn subscribe_preview(&self, subscribed: bool) {
        let mut shared = self.0.shared.lock().unwrap();
        shared.preview_subscribed = subscribed;
        if !subscribed {
            shared.preview = None;
        }
    }

    pub fn consume_notification(&self) -> Option<PreviewFrame> {
        let mut shared = self.0.shared.lock().unwrap();
        shared.notification_pending = false;
        let generation = shared.generation;
        shared
            .preview
            .take()
            .filter(|frame| frame.generation == generation)
    }

    pub fn shutdown(&self) -> bool {
        {
            let mut shared = self.0.shared.lock().unwrap();
            if !shared.shutting_down {
                shared.shutting_down = true;
                shared.generation += 1;
                let _ = self.0.commands.send(Command::Shutdown);
            }
        }
        let mut thread = self.0.thread.lock().unwrap();
        let Some(handle) = thread.as_ref() else {
            return true;
        };
        let completed = handle.is_finished()
            || self
                .0
                .done
                .lock()
                .unwrap()
                .recv_timeout(self.0.shutdown_wait)
                .is_ok();
        if completed {
            let _ = thread.take().unwrap().join();
            true
        } else {
            diag!(
                "camera: shutdown timed out; owner not responding, camera may still be held until process exit"
            );
            false
        }
    }
}
