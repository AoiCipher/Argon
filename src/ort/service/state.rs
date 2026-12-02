use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::diag;
use crate::ort::face::SolvedFrame;

use super::super::source::{CameraSource, DeviceInfo, Frame, StartRequest};
use super::status::Inference;
use super::status::{Notify, PreviewFrame, Signal, State, Tracking};

/// Windows can transiently fail to reopen a camera (0xC00D3704) within ~0.5 s
/// of closing it. Wait at least this long after a close before opening again.
#[cfg(not(test))]
pub(super) const RESTART_SETTLE: Duration = Duration::from_secs(1);
#[cfg(test)]
pub(crate) const RESTART_SETTLE: Duration = Duration::from_millis(20);

pub(super) const SETTLE_POLL: Duration = Duration::from_millis(5);

pub(super) struct Shared {
    pub(super) generation: u64,
    pub(super) status_generation: u64,
    pub(super) state: State,
    pub(super) frame_started: Option<Instant>,
    pub(super) frame_completed: Option<Instant>,
    pub(super) preview_subscribed: bool,
    pub(super) tracking: Option<Tracking>,
    pub(super) preview: Option<PreviewFrame>,
    pub(super) notification_pending: bool,
    pub(super) shutting_down: bool,
    #[cfg(test)]
    pub(super) history: Vec<(u64, State)>,
}

pub(super) enum Command {
    ListDevices(mpsc::Sender<Result<Vec<DeviceInfo>, String>>),
    ListModes {
        index: u32,
        reply: mpsc::Sender<Result<Vec<super::super::source::ModeInfo>, String>>,
    },
    Start {
        generation: u64,
        request: StartRequest,
    },
    Stop {
        generation: u64,
    },
    Reload {
        reply: mpsc::Sender<Result<(), String>>,
    },
    Shutdown,
}

pub(super) fn state(shared: &Mutex<Shared>, generation: u64, next: State, notify: &Notify) {
    let mut shared = shared.lock().unwrap();
    if generation != shared.generation {
        return;
    }
    let changed = shared.state != next;
    if let State::Failed { kind, message } = &next {
        diag!("camera: {kind:?}: {message}");
    }
    shared.state = next;
    shared.status_generation = generation;
    #[cfg(test)]
    {
        let current = shared.state.clone();
        shared.history.push((generation, current));
    }
    // Notify before releasing the lock so observers of the new state are
    // already counted as notified.
    if changed {
        notify(Signal::Data);
    }
}

pub(super) fn release(
    camera: &mut dyn CameraSource,
    inference: &mut Option<Box<dyn Inference>>,
    shared: &Mutex<Shared>,
    generation: u64,
    last_close: &mut Option<Instant>,
    notify: &Notify,
) {
    state(shared, generation, State::Stopping, notify);
    camera.close();
    drop(inference.take());
    *last_close = Some(Instant::now());
    let mut data = shared.lock().unwrap();
    if data.generation == generation {
        data.tracking = None;
        data.preview = None;
        data.frame_started = None;
        data.frame_completed = None;
    }
    drop(data);
    state(shared, generation, State::Stopped, notify);
}

pub(super) fn publish(
    shared: &Mutex<Shared>,
    generation: u64,
    frame: Frame,
    solved: SolvedFrame,
    provider: &str,
    notify: &Notify,
) {
    let mut data = shared.lock().unwrap();
    if data.generation != generation || data.shutting_down {
        return;
    }
    data.tracking = Some(Tracking {
        generation,
        sequence: frame.sequence,
        timestamp: frame.timestamp,
        landmarks: solved.landmarks.clone(),
        frame: solved.frame,
        raw: solved.raw,
        filtered: solved.filtered,
        eye_ratio: solved.eye_ratio,
        gate_stats: solved.gate_stats,
        solve_us: solved.solve_us,
        solved: solved.solved,
        provider: provider.into(),
    });
    if data.preview_subscribed {
        data.preview = Some(PreviewFrame {
            generation,
            frame,
            landmarks: solved.landmarks,
        });
    }
    if !data.notification_pending {
        data.notification_pending = true;
        drop(data);
        notify(Signal::Data);
    }
}
