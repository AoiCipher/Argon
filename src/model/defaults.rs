//! Fallback sidecar mappings for models without a `.vtube.json` file. A
//! character's own sidecar always wins; these reuse the common sidecar ranges
//! so the twelve solved channels stay usable on any model.

use super::bundle::ParamMapping;

type Row = (&'static str, &'static str, f32, f32, f32, f32);

const ROWS: [Row; 12] = [
    ("BrowLeftY", "ParamBrowLY", 0.0, 1.0, -1.0, 1.0),
    ("BrowRightY", "ParamBrowRY", 0.0, 1.0, -1.0, 1.0),
    ("EyeOpenLeft", "ParamEyeLOpen", 0.0, 1.0, 0.0, 1.9),
    ("EyeOpenRight", "ParamEyeROpen", 0.0, 1.0, 0.0, 1.9),
    ("EyeRightX", "ParamEyeBallX", -1.0, 1.0, 1.0, -1.0),
    ("EyeRightY", "ParamEyeBallY", -1.0, 1.0, -1.0, 1.0),
    ("FaceAngleX", "ParamAngleX", -30.0, 30.0, -30.0, 30.0),
    ("FaceAngleY", "ParamAngleY", -20.0, 20.0, -30.0, 30.0),
    ("FaceAngleZ", "ParamAngleZ", -30.0, 30.0, -30.0, 30.0),
    ("MouthOpen", "ParamMouthOpenY", 0.0, 1.0, 0.0, 2.3),
    ("MouthSmile", "ParamMouthForm", 0.0, 1.0, -1.0, 1.0),
    ("MouthX", "ParamMouthX", -1.0, 1.0, -1.0, 1.0),
];

pub(crate) fn mappings() -> Vec<ParamMapping> {
    ROWS.iter()
        .map(
            |(input, output, input_low, input_high, output_low, output_high)| ParamMapping {
                input: (*input).into(),
                output: (*output).into(),
                input_low: *input_low,
                input_high: *input_high,
                output_low: *output_low,
                output_high: *output_high,
                use_blinking: false,
                use_breathing: false,
                smoothing: 0,
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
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
}
