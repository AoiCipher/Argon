use super::*;
use crate::model::TrackingFrame;

#[test]
fn defaults_cover_every_tracking_channel_once() {
    let mappings = mappings();
    assert_eq!(mappings.len(), TrackingFrame::INPUT_NAMES.len());
    let mut inputs: Vec<&str> = mappings
        .iter()
        .map(|mapping| mapping.input.as_str())
        .collect();
    inputs.sort_unstable();
    let mut expected = TrackingFrame::INPUT_NAMES.to_vec();
    expected.sort_unstable();
    assert_eq!(inputs, expected);
}

#[test]
fn defaults_use_the_model_neutral_for_each_range() {
    let mappings = mappings();
    let mouth = mappings
        .iter()
        .find(|mapping| mapping.input == "MouthSmile")
        .unwrap();
    assert_eq!(mouth.output_low, -1.0);
    assert_eq!(mouth.output_high, 1.0);
    let gaze = mappings
        .iter()
        .find(|mapping| mapping.input == "EyeRightX")
        .unwrap();
    assert_eq!(gaze.output_low, 1.0);
    assert_eq!(gaze.output_high, -1.0);
}
