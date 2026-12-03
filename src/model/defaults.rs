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
mod tests;
