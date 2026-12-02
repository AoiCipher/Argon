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
mod tests {
    use super::*;
    use crate::model::TrackingFrame;
    use crate::ort::face::solver::{CHANNEL_SIGN, sign_channels};

    #[test]
    fn rest_values_stay_inside_every_channel_range() {
        for (index, rest) in REST.iter().enumerate() {
            assert!(
                *rest >= LOW[index] && *rest <= HIGH[index],
                "{} rest is out of range",
                TrackingFrame::INPUT_NAMES[index]
            );
        }
        assert_eq!(CHANNEL_SIGN.len(), REST.len());
    }

    #[test]
    fn first_face_becomes_the_neutral_reference() {
        let mut calibration = Calibration::new();
        let neutral = [0.5; 12];
        assert_eq!(calibration.apply(neutral), REST);
        assert!(calibration.is_ready());
    }

    #[test]
    fn later_faces_move_relative_to_the_reference_and_clamp() {
        let mut calibration = Calibration::new();
        let neutral = [0.5; 12];
        calibration.apply(neutral);
        let mut moved = neutral;
        moved[6] = 0.75;
        moved[0] = 1.0;
        let values = calibration.apply(moved);
        assert!(values[6] > REST[6]);
        assert_eq!(values[0], HIGH[0]);
        let signed = sign_channels(values, CHANNEL_SIGN);
        assert!(
            signed[0] < REST[0],
            "brow raise is above rest after the sign"
        );
    }

    #[test]
    fn reset_recaptures_the_next_face() {
        let mut calibration = Calibration::new();
        let neutral = [0.5; 12];
        calibration.apply(neutral);
        let mut second = neutral;
        second[7] = 0.9;
        calibration.reset();
        assert!(!calibration.is_ready());
        assert_eq!(calibration.apply(second), REST);
    }
}
