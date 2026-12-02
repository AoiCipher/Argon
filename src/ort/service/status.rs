use std::sync::Arc;
use std::time::Instant;

use crate::model::TrackingFrame;
use crate::ort::face::SolvedFrame;

use super::super::source::{DeviceInfo, Format, Frame};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    OpenFailed,
    DeviceLost,
    ReadError,
    InferenceSetupFailed,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Stopped,
    Starting,
    Running {
        device: DeviceInfo,
        format: Format,
        measured_fps: Option<f64>,
        provider: String,
    },
    Stopping,
    Failed {
        kind: FailureKind,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct Status {
    pub generation: u64,
    pub state: State,
    pub not_responding: bool,
}

#[derive(Debug, Clone)]
pub struct Tracking {
    pub generation: u64,
    pub sequence: u64,
    pub timestamp: Instant,
    pub landmarks: Option<Vec<[f32; 2]>>,
    /// Solved on the inference thread; the render thread copies this value.
    pub(crate) frame: TrackingFrame,
    pub(crate) raw: [f32; 12],
    pub(crate) filtered: [f32; 12],
    pub(crate) eye_ratio: f32,
    pub(crate) gate_stats: crate::ort::face::gates::GateStats,
    pub solve_us: u32,
    pub(crate) solved: bool,
    pub provider: String,
}

#[derive(Debug)]
pub struct PreviewFrame {
    pub generation: u64,
    pub frame: Frame,
    pub landmarks: Option<Vec<[f32; 2]>>,
}

pub enum Signal {
    Data,
    OpenPreview {
        generation: u64,
        width: u32,
        height: u32,
    },
}

pub(crate) trait Inference {
    fn run(&mut self, frame: &Frame) -> SolvedFrame;
    fn provider(&self) -> &str;
}

pub(super) type Setup = Box<dyn FnMut() -> Result<Box<dyn Inference>, String> + Send>;
pub(super) type Notify = Arc<dyn Fn(Signal) + Send + Sync>;

/// Latest camera frame waiting to be picked up by the event loop thread.
#[derive(Debug)]
pub struct CameraFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Normalized landmark points (x, y) in 0..1, origin top-left. None when no face is tracked.
    pub landmarks: Option<Vec<[f32; 2]>>,
}
