//! Landmark layout and face-to-channel solving. This runs beside the ONNX
//! sessions on the inference thread; the render thread only reads the result.

use crate::model::TrackingFrame;

use self::gates::GateStats;

/// One landmark in full-frame coordinates: x right, y down, z toward the
/// camera negative. x and z are normalised by frame width, y by height.
pub(crate) type Point = [f32; 3];

pub(crate) mod calibration;
pub(crate) mod filter;
pub(crate) mod gates;
#[cfg(test)]
mod ground_truth;
pub(crate) mod layout;
pub(crate) mod solver;

pub(crate) use solver::FaceSolver;

/// One inference output: landmarks for the preview plus the single fixed
/// tracking frame the rest of the app consumes.
#[derive(Debug, Clone)]
pub(crate) struct SolvedFrame {
    pub landmarks: Option<Vec<[f32; 2]>>,
    pub frame: TrackingFrame,
    /// Inference-thread solve time, carried through to debug metrics.
    pub solve_us: u32,
    /// False when the throttled path repeated the previous solve.
    pub solved: bool,
    /// Raw metrics before calibration and channel signing, for the debug probe.
    pub raw: [f32; 12],
    /// Values after the jitter filter, for the jitter metric.
    pub filtered: [f32; 12],
    /// Outer-eye span over face width, for the plausibility gate.
    pub eye_ratio: f32,
    /// Gate counters from the frame that produced this sample.
    pub gate_stats: GateStats,
}
