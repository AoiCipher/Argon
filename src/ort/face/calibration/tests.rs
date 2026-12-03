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
