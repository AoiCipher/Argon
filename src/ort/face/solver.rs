use std::sync::Once;

use crate::model::TrackingFrame;

use super::Point;
use super::calibration::{Calibration, REST};
use super::layout::{FaceLayout, RIGID, RIGID_COUNT};

/// Sign applied to each channel after it is centred on its rest value. The
/// sidecar reverses eye-x, so the solver keeps the raw image-space offset.
pub(crate) const CHANNEL_SIGN: [f32; 12] = [
    -1.0, -1.0, 1.0, 1.0, 1.0, -1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
];

/// Iris centres travel well inside the eyelid corners, so the raw offset needs
/// extra gain before it reaches the sidecar's full gaze range.
const GAZE_GAIN: f32 = 1.35;

static UNSUPPORTED_COUNT: Once = Once::new();
static NO_GAZE: Once = Once::new();
static LAYOUT_LOGGED: Once = Once::new();

/// The calibrated, signed frame for one inference output.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SolvedChannels {
    pub frame: TrackingFrame,
    pub raw: [f32; 12],
    /// Outer-eye span divided by face width, used by the presence gate.
    pub eye_ratio: f32,
}

/// Turns one mesh output into the single fixed handoff frame. The layout is
/// read from the output count, never from a hard-coded model or character.
#[derive(Debug, Clone)]
pub(crate) struct FaceSolver {
    calibration: Calibration,
    signs: [f32; 12],
}

impl Default for FaceSolver {
    fn default() -> Self {
        Self::new()
    }
}

impl FaceSolver {
    pub(crate) fn new() -> Self {
        Self::with_signs(CHANNEL_SIGN)
    }

    pub(crate) fn with_signs(signs: [f32; 12]) -> Self {
        Self {
            calibration: Calibration::new(),
            signs,
        }
    }

    pub(crate) fn is_calibrated(&self) -> bool {
        self.calibration.is_ready()
    }

    #[cfg(test)]
    pub(crate) fn solve(
        &mut self,
        points: &[Point],
        width: u32,
        height: u32,
    ) -> Option<TrackingFrame> {
        self.solve_detailed(points, width, height)
            .map(|solved| solved.frame)
    }

    pub(crate) fn solve_detailed(
        &mut self,
        points: &[Point],
        width: u32,
        height: u32,
    ) -> Option<SolvedChannels> {
        let Some(layout) = FaceLayout::from_count(points.len()) else {
            UNSUPPORTED_COUNT.call_once(|| {
                crate::diag!(
                    "tracking: unsupported landmark count {}; face tracking disabled",
                    points.len()
                );
            });
            return None;
        };
        if layout.image_right_iris().is_none() {
            NO_GAZE.call_once(|| {
                crate::diag!(
                    "{} gaze unavailable on 468-point landmarks; eye-x/y stay at rest",
                    crate::logging::tag::WARN_TRACK
                );
            });
        }
        LAYOUT_LOGGED.call_once(|| {
            crate::diag!(
                "{} landmark layout count={} irises={}",
                crate::logging::tag::DEBUG_TRACK,
                layout.count(),
                layout.image_left_iris().is_some()
            );
        });

        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let unit = |p: Point| -> Point { [p[0] * aspect, p[1], p[2] * aspect] };
        let upoint = |index: usize| points.get(index).copied().map(unit);

        let rigid: [Point; RIGID_COUNT] =
            std::array::from_fn(|index| upoint(RIGID[index]).unwrap_or([0.0, 0.0, 0.0]));
        self.calibration.capture_neutral(rigid);
        let angles = self
            .calibration
            .neutral()
            .map_or([0.0; 3], |neutral| orientation(&neutral, &rigid));

        let left_eye = layout.image_left_eye();
        let right_eye = layout.image_right_eye();
        let left_outer = upoint(left_eye.outer)?;
        let left_inner = upoint(left_eye.inner)?;
        let right_outer = upoint(right_eye.outer)?;
        let right_inner = upoint(right_eye.inner)?;
        let left_mid = midpoint(left_outer, left_inner);
        let right_mid = midpoint(right_outer, right_inner);
        let eye_span = distance(left_outer, right_outer).max(f32::EPSILON);
        let face_left = upoint(FaceLayout::FACE_LEFT)?;
        let face_right = upoint(FaceLayout::FACE_RIGHT)?;
        let face_width = distance(face_left, face_right).max(f32::EPSILON);
        let eye_ratio = eye_span / face_width;

        let nose = upoint(FaceLayout::NOSE_TIP)?;
        let chin = upoint(FaceLayout::CHIN)?;
        let face_scale = eye_span
            .max(face_width * 0.45)
            .max(distance(nose, chin) * 0.4);

        let eye_open = |eye: super::layout::EyePoints| -> Option<f32> {
            let upper = upoint(eye.upper)?;
            let lower = upoint(eye.lower)?;
            Some(((lower[1] - upper[1]) / eye_span * 3.0).clamp(0.0, 1.0))
        };

        let brow = |indices: [usize; 3]| -> Option<f32> {
            let first = upoint(indices[0])?;
            let second = upoint(indices[1])?;
            let third = upoint(indices[2])?;
            let average_y = (first[1] + second[1] + third[1]) / 3.0;
            let eye_y = if indices == FaceLayout::BROW_LEFT {
                left_mid[1]
            } else {
                right_mid[1]
            };
            Some((0.5 + (average_y - eye_y) / eye_span).clamp(0.0, 1.0))
        };

        let mouth_left = upoint(FaceLayout::MOUTH_LEFT)?;
        let mouth_right = upoint(FaceLayout::MOUTH_RIGHT)?;
        let mouth_upper = upoint(FaceLayout::MOUTH_UPPER)?;
        let mouth_lower = upoint(FaceLayout::MOUTH_LOWER)?;
        let mouth_center = midpoint(mouth_upper, mouth_lower);
        let mouth_width = distance(mouth_left, mouth_right).max(f32::EPSILON);
        // Clamp after calibration; clamping here would erase the open range.
        let mouth_open = (distance(mouth_upper, mouth_lower) / face_scale * 7.0).max(0.0);
        let mouth_smile =
            ((mouth_center[1] - (mouth_left[1] + mouth_right[1]) * 0.5) / mouth_width * 1.6 + 0.5)
                .clamp(0.0, 1.0);
        let mouth_x = ((mouth_center[0] - nose[0]) / face_scale * 4.0).clamp(-1.0, 1.0);

        let (gaze_x, gaze_y, gaze_valid) =
            gaze(layout, &upoint, right_eye).unwrap_or((REST[4], REST[5], false));

        let raw = [
            brow(FaceLayout::BROW_LEFT)?,
            brow(FaceLayout::BROW_RIGHT)?,
            eye_open(left_eye)?,
            eye_open(right_eye)?,
            gaze_x,
            gaze_y,
            angles[0],
            angles[1],
            angles[2],
            mouth_open,
            mouth_smile,
            mouth_x,
        ];
        let mut calibrated = self.calibration.apply(raw);
        if !gaze_valid {
            calibrated[4] = REST[4];
            calibrated[5] = REST[5];
        }
        let mut valid = [true; 12];
        valid[4] = gaze_valid;
        valid[5] = gaze_valid;
        Some(SolvedChannels {
            raw,
            eye_ratio,
            frame: TrackingFrame::from_channels_with_valid(
                sign_channels(calibrated, self.signs),
                valid,
            ),
        })
    }
}

pub(crate) fn sign_channels(values: [f32; 12], signs: [f32; 12]) -> [f32; 12] {
    std::array::from_fn(|index| REST[index] + (values[index] - REST[index]) * signs[index])
}

/// Head angles from the rotation taking the neutral rigid frame to this one.
/// Positive yaw is the user's right, positive pitch is chin up, positive roll
/// is a tilt to the user's right.
fn orientation(neutral: &[Point; RIGID_COUNT], current: &[Point; RIGID_COUNT]) -> [f32; 3] {
    let n = basis(neutral);
    let c = basis(current);
    let yaw = dot(c[2], n[0]);
    let forward = dot(c[2], n[2]);
    let pitch = dot(c[2], n[1]);
    let roll = dot(c[1], n[0]);
    let down = dot(c[1], n[1]);
    [
        yaw.atan2(forward).to_degrees(),
        pitch.atan2(forward).to_degrees(),
        roll.atan2(down).to_degrees(),
    ]
}

fn basis(points: &[Point; RIGID_COUNT]) -> [Point; 3] {
    let left = midpoint(points[2], points[3]);
    let right = midpoint(points[4], points[5]);
    let ex = normalize(sub(right, left));
    let down = sub(points[1], midpoint(left, right));
    let ey = normalize(sub(down, scale(ex, dot(down, ex))));
    let ez = cross(ex, ey);
    [ex, ey, ez]
}

fn gaze(
    layout: FaceLayout,
    point: &impl Fn(usize) -> Option<Point>,
    eye: super::layout::EyePoints,
) -> Option<(f32, f32, bool)> {
    let iris = layout.image_right_iris()?;
    let center = point(iris.center)?;
    let radius = iris
        .ring
        .iter()
        .filter_map(|&index| point(index))
        .map(|edge| distance(center, edge))
        .fold(0.0, f32::max);
    if radius < f32::EPSILON {
        return None;
    }
    let outer = point(eye.outer)?;
    let inner = point(eye.inner)?;
    let upper = point(eye.upper)?;
    let lower = point(eye.lower)?;
    let x_span = outer[0] - inner[0];
    let y_span = lower[1] - upper[1];
    if x_span.abs() < f32::EPSILON || y_span.abs() < f32::EPSILON {
        return None;
    }
    let x = (((center[0] - inner[0]) / x_span * 2.0 - 1.0) * GAZE_GAIN).clamp(-1.0, 1.0);
    let y = (((center[1] - upper[1]) / y_span * 2.0 - 1.0) * GAZE_GAIN).clamp(-1.0, 1.0);
    Some((x, y, true))
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|index| a[index] - b[index])
}

fn scale(a: Point, factor: f32) -> Point {
    std::array::from_fn(|index| a[index] * factor)
}

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(a: Point) -> Point {
    let length = dot(a, a).sqrt();
    if length < f32::EPSILON {
        return [0.0; 3];
    }
    scale(a, 1.0 / length)
}

fn distance(a: Point, b: Point) -> f32 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

fn midpoint(a: Point, b: Point) -> Point {
    std::array::from_fn(|index| (a[index] + b[index]) * 0.5)
}

#[cfg(test)]
mod tests;
