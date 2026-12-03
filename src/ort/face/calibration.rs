//! Neutral reference for the twelve solver channels and the rigid head pose.

use super::Point;
use super::layout::RIGID_COUNT;

/// Rest values in each sidecar channel's input units.
pub(crate) const REST: [f32; 12] = [0.5, 0.5, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0];

const LOW: [f32; 12] = [
    0.0, 0.0, 0.0, 0.0, -1.0, -1.0, -30.0, -30.0, -30.0, 0.0, 0.0, -1.0,
];
const HIGH: [f32; 12] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 30.0, 30.0, 30.0, 1.0, 1.0, 1.0,
];

#[derive(Debug, Default, Clone)]
pub(crate) struct Calibration {
    baseline: Option<[f32; 12]>,
    neutral: Option<[Point; RIGID_COUNT]>,
}

impl Calibration {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn is_ready(&self) -> bool {
        self.baseline.is_some()
    }

    #[cfg(test)]
    pub(crate) fn reset(&mut self) {
        self.baseline = None;
        self.neutral = None;
    }

    pub(crate) fn apply(&mut self, values: [f32; 12]) -> [f32; 12] {
        let Some(baseline) = self.baseline else {
            self.baseline = Some(values);
            return REST;
        };
        std::array::from_fn(|index| {
            (REST[index] + values[index] - baseline[index]).clamp(LOW[index], HIGH[index])
        })
    }

    pub(crate) fn neutral(&self) -> Option<[Point; RIGID_COUNT]> {
        self.neutral
    }

    pub(crate) fn capture_neutral(&mut self, points: [Point; RIGID_COUNT]) {
        if self.neutral.is_none() {
            self.neutral = Some(points);
        }
    }
}

#[cfg(test)]
mod tests;
