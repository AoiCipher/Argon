//! The tracking contract: one input frame with fixed, named channels and the
//! load-time binding of VTube parameter mappings onto model parameter uids.
//!
//! Names are resolved once, when the model loads. Applying a frame only walks
//! numeric indices and writes `ParamHost::set_scratch`, so the per-frame path
//! never hashes or allocates a string.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::diag;

use super::ayagami_host::{ParamHost, ParamRegistry};
use super::bundle::ModelBundle;
use crate::ort::face::calibration::REST;

/// One frame of tracker output, in the raw units the sidecar declares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TrackingFrame {
    pub active: bool,
    /// False when a channel has no usable landmark input this frame.
    pub valid: [bool; 12],
    pub brow_left_y: f32,
    pub brow_right_y: f32,
    pub eye_open_left: f32,
    pub eye_open_right: f32,
    pub eye_right_x: f32,
    pub eye_right_y: f32,
    pub face_angle_x: f32,
    pub face_angle_y: f32,
    pub face_angle_z: f32,
    pub mouth_open: f32,
    pub mouth_smile: f32,
    pub mouth_x: f32,
}

impl Default for TrackingFrame {
    fn default() -> Self {
        Self {
            active: false,
            valid: [true; 12],
            brow_left_y: 0.0,
            brow_right_y: 0.0,
            eye_open_left: 0.0,
            eye_open_right: 0.0,
            eye_right_x: 0.0,
            eye_right_y: 0.0,
            face_angle_x: 0.0,
            face_angle_y: 0.0,
            face_angle_z: 0.0,
            mouth_open: 0.0,
            mouth_smile: 0.0,
            mouth_x: 0.0,
        }
    }
}

impl TrackingFrame {
    /// Deterministic synthetic frame for tests. Each channel
    /// stays inside the range the sidecar mappings expect.
    #[cfg(test)]
    pub(crate) fn debug(t: f32) -> Self {
        let wave = |speed: f32, phase: f32| (speed * t + phase).sin();
        Self {
            active: true,
            valid: [true; 12],
            brow_left_y: 0.5 + 0.3 * wave(1.3, 0.0),
            brow_right_y: 0.5 + 0.3 * wave(1.1, 1.0),
            eye_open_left: 0.7 + 0.25 * wave(0.9, 0.5),
            eye_open_right: 0.7 + 0.25 * wave(0.9, 0.7),
            eye_right_x: 0.3 * wave(1.7, 2.0),
            eye_right_y: 0.3 * wave(1.4, 2.5),
            face_angle_x: 15.0 * wave(0.6, 0.0),
            face_angle_y: 12.0 * wave(0.5, 1.5),
            face_angle_z: 8.0 * wave(0.4, 3.0),
            mouth_open: 0.3 + 0.2 * wave(2.0, 0.0),
            mouth_smile: 0.5 + 0.3 * wave(0.3, 1.0),
            mouth_x: 0.2 * wave(1.1, 4.0),
        }
    }

    pub(crate) const INPUT_NAMES: [&'static str; 12] = [
        "BrowLeftY",
        "BrowRightY",
        "EyeOpenLeft",
        "EyeOpenRight",
        "EyeRightX",
        "EyeRightY",
        "FaceAngleX",
        "FaceAngleY",
        "FaceAngleZ",
        "MouthOpen",
        "MouthSmile",
        "MouthX",
    ];

    /// One sidecar input backed by two solved channels.
    pub(crate) const BROWS_MEAN: usize = 12;

    pub(crate) fn input_index(name: &str) -> Option<usize> {
        match name {
            "Brows" => Some(Self::BROWS_MEAN),
            "EyeLeftX" => Some(4),
            "EyeLeftY" => Some(5),
            _ => Self::INPUT_NAMES
                .iter()
                .position(|candidate| *candidate == name),
        }
    }

    pub(crate) fn rest_value(index: usize) -> f32 {
        if index == Self::BROWS_MEAN {
            (REST[0] + REST[1]) * 0.5
        } else {
            REST[index]
        }
    }

    pub(crate) fn from_channels_with_valid(values: [f32; 12], valid: [bool; 12]) -> Self {
        Self {
            active: true,
            valid,
            brow_left_y: values[0],
            brow_right_y: values[1],
            eye_open_left: values[2],
            eye_open_right: values[3],
            eye_right_x: values[4],
            eye_right_y: values[5],
            face_angle_x: values[6],
            face_angle_y: values[7],
            face_angle_z: values[8],
            mouth_open: values[9],
            mouth_smile: values[10],
            mouth_x: values[11],
        }
    }

    pub(crate) fn values(&self) -> [f32; 12] {
        [
            self.brow_left_y,
            self.brow_right_y,
            self.eye_open_left,
            self.eye_open_right,
            self.eye_right_x,
            self.eye_right_y,
            self.face_angle_x,
            self.face_angle_y,
            self.face_angle_z,
            self.mouth_open,
            self.mouth_smile,
            self.mouth_x,
        ]
    }

    fn value(&self, index: usize) -> f32 {
        match index {
            0 => self.brow_left_y,
            1 => self.brow_right_y,
            2 => self.eye_open_left,
            3 => self.eye_open_right,
            4 => self.eye_right_x,
            5 => self.eye_right_y,
            6 => self.face_angle_x,
            7 => self.face_angle_y,
            8 => self.face_angle_z,
            9 => self.mouth_open,
            10 => self.mouth_smile,
            11 => self.mouth_x,
            Self::BROWS_MEAN => (self.brow_left_y + self.brow_right_y) * 0.5,
            _ => 0.0,
        }
    }

    fn is_valid(&self, index: usize) -> bool {
        if index == Self::BROWS_MEAN {
            self.valid[0] && self.valid[1]
        } else {
            self.valid.get(index).copied().unwrap_or(false)
        }
    }
}

/// Age at which a published frame is no longer safe to drive the model.
#[cfg(test)]
pub(crate) const TRACKING_STALE: Duration = Duration::from_millis(500);
/// Time spent blending into live tracking.
#[cfg(test)]
pub(crate) const TRACKING_RAMP_IN: Duration = Duration::from_millis(200);
/// Time spent blending back to idle after tracking is lost.
#[cfg(test)]
pub(crate) const TRACKING_RAMP_OUT: Duration = Duration::from_millis(500);

/// One published frame and the capture time used to judge staleness.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TrackingSample {
    pub(crate) frame: TrackingFrame,
    pub(crate) timestamp: Instant,
    pub(crate) sequence: u64,
    pub(crate) solve_us: u32,
    pub(crate) solved: bool,
    pub(crate) raw: [f32; 12],
    pub(crate) filtered: [f32; 12],
    pub(crate) eye_ratio: f32,
    pub(crate) gate_stats: crate::ort::face::gates::GateStats,
}

/// Time source injected by tests; production uses the system clock.
pub(crate) trait Clock {
    fn now(&self) -> Instant;
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// The frame to apply on one render tick, with its ramp state attached.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TrackingStatus {
    pub frame: TrackingFrame,
    pub weight: f32,
    pub active: bool,
    pub raw: [f32; 12],
}

/// Keeps the latest usable sample and blends tracking in and out so a lost
/// camera returns to the idle pose instead of snapping.
#[derive(Debug, Clone)]
pub(crate) struct TrackingGate<C = SystemClock> {
    clock: C,
    /// Last two solved endpoints, held so rendered frames move between solves.
    prev: Option<TrackingSample>,
    last: Option<TrackingSample>,
    /// Frame currently shown, eased toward the newest solve on render ticks.
    display: Option<TrackingFrame>,
    /// Newest published sample, including throttled repeats.
    seen: Option<TrackingSample>,
    weight: f32,
    stale: Duration,
    ramp_in: Duration,
    ramp_out: Duration,
}

impl<C: Clock> TrackingGate<C> {
    #[cfg(test)]
    pub(crate) fn new(clock: C) -> Self {
        Self::with_durations(clock, TRACKING_STALE, TRACKING_RAMP_IN, TRACKING_RAMP_OUT)
    }

    pub(crate) fn with_durations(
        clock: C,
        stale: Duration,
        ramp_in: Duration,
        ramp_out: Duration,
    ) -> Self {
        Self {
            clock,
            prev: None,
            last: None,
            display: None,
            seen: None,
            weight: 0.0,
            stale,
            ramp_in,
            ramp_out,
        }
    }

    /// Store a fresh sample. Stale input leaves the last frame in place so the
    /// ramp can fade it out.
    pub(crate) fn set(&mut self, sample: Option<TrackingSample>) {
        let now = self.clock.now();
        let Some(sample) = sample else {
            return;
        };
        if now.saturating_duration_since(sample.timestamp) > self.stale {
            return;
        }
        self.seen = Some(sample);
        // A published sample is read on several render ticks. Only a new
        // camera frame may move the motion endpoints.
        if !sample.solved
            || self
                .last
                .is_some_and(|last| last.sequence == sample.sequence)
        {
            return;
        }
        // A lost frame starts the fade-out; keep the last live endpoints so the
        // model eases back to idle instead of jumping to the neutral pose.
        if !sample.frame.active {
            return;
        }
        let continuous = self.last.is_some_and(|last| {
            last.frame.active
                && now.saturating_duration_since(last.timestamp) <= self.stale
                && sample.timestamp.saturating_duration_since(last.timestamp) <= self.stale
        });
        if !continuous {
            self.display = None;
        }
        self.prev = if continuous { self.last } else { None };
        self.last = Some(sample);
    }

    /// The newest published sample, used by debug metrics.
    pub(crate) fn sample(&self) -> Option<TrackingSample> {
        self.seen
    }

    /// Ease the shown frame toward the newest solve on every render tick, so
    /// a solve arriving between frames never snaps the model backwards.
    fn smoothed(&mut self, dt: f32) -> TrackingFrame {
        let Some(last) = self.last else {
            return TrackingFrame::default();
        };
        let target = last.frame;
        let Some(display) = self.display else {
            self.display = Some(target);
            return target;
        };
        let span = self.prev.map_or(Duration::from_millis(33), |prev| {
            let span = last.timestamp.saturating_duration_since(prev.timestamp);
            if span.is_zero() || span > self.stale {
                Duration::from_millis(33)
            } else {
                span / 3
            }
        });
        let tau = span.as_secs_f32().clamp(0.016, 0.100);
        let alpha = 1.0 - (-dt.max(0.0) / tau).exp();
        let target_values = target.values();
        let display_values = display.values();
        let mut values = target_values;
        for (index, value) in values.iter_mut().enumerate() {
            if display.valid[index] && target.valid[index] {
                *value =
                    display_values[index] + (target_values[index] - display_values[index]) * alpha;
            }
        }
        let frame = TrackingFrame::from_channels_with_valid(values, target.valid);
        self.display = Some(frame);
        frame
    }

    /// Advance the ramp and return the frame to apply on this render tick.
    pub(crate) fn step(&mut self, dt: f32) -> TrackingStatus {
        let now = self.clock.now();
        let active = self.seen.is_some_and(|sample| {
            sample.frame.active && now.saturating_duration_since(sample.timestamp) <= self.stale
        });
        let target = if active { 1.0 } else { 0.0 };
        let ramp = if self.weight < target {
            self.ramp_in
        } else {
            self.ramp_out
        };
        let step = dt.max(0.0) / ramp.as_secs_f32().max(f32::EPSILON);
        self.weight = if self.weight < target {
            (self.weight + step).min(target)
        } else {
            (self.weight - step).max(target)
        };
        TrackingStatus {
            frame: self.smoothed(dt),
            weight: self.weight,
            active,
            raw: self.last.map_or([0.0; 12], |sample| sample.raw),
        }
    }
}

/// A sidecar mapping resolved to numeric channels and a model uid.
#[derive(Debug, Clone)]
struct BoundMapping {
    input_index: usize,
    output_uid: u32,
    input_low: f32,
    input_high: f32,
    output_low: f32,
    output_high: f32,
    neutral_output: f32,
    output_min: f32,
    output_max: f32,
    use_blinking: bool,
    use_breathing: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TrackingBinding {
    mappings: Vec<BoundMapping>,
    warnings: Vec<String>,
    snap_eye_close: bool,
}

impl TrackingBinding {
    pub(crate) fn new(bundle: &ModelBundle, registry: &ParamRegistry) -> Self {
        let mut binding = Self {
            snap_eye_close: bundle.parameters.is_empty(),
            ..Self::default()
        };
        let mut warned_inputs = HashSet::new();
        for mapping in bundle.mappings() {
            if mapping.input.is_empty() {
                continue;
            }
            let Some(input_index) = TrackingFrame::input_index(&mapping.input) else {
                if warned_inputs.insert(mapping.input.clone()) {
                    binding.warnings.push(format!(
                        "unknown tracking input '{}'; mapping to '{}' is inert",
                        mapping.input, mapping.output
                    ));
                }
                continue;
            };
            let Some(output_uid) = registry.uid_of(&mapping.output) else {
                binding.warnings.push(format!(
                    "mapping output '{}' is not a model parameter; inert",
                    mapping.output
                ));
                continue;
            };
            let meta = registry
                .get(output_uid)
                .expect("uid came from this registry");
            binding.mappings.push(BoundMapping {
                input_index,
                output_uid,
                input_low: mapping.input_low,
                input_high: mapping.input_high,
                output_low: mapping.output_low,
                output_high: mapping.output_high,
                neutral_output: map_range(
                    TrackingFrame::rest_value(input_index),
                    mapping.input_low,
                    mapping.input_high,
                    mapping.output_low,
                    mapping.output_high,
                ),
                output_min: meta.min,
                output_max: meta.max,
                use_blinking: mapping.use_blinking,
                use_breathing: mapping.use_breathing,
            });
        }
        binding
    }

    /// Number of mappings that resolved to a live channel and parameter.
    pub(crate) fn active_count(&self) -> usize {
        self.mappings.len()
    }

    #[cfg(test)]
    pub(crate) fn mapped_uids(&self) -> Vec<u32> {
        self.mappings
            .iter()
            .map(|mapping| mapping.output_uid)
            .collect()
    }

    /// First model parameter uid driven by `input_index`, for the debug probe.
    pub(crate) fn output_for_input(&self, input_index: usize) -> Option<u32> {
        self.mappings
            .iter()
            .find(|mapping| mapping.input_index == input_index)
            .map(|mapping| mapping.output_uid)
    }

    pub(crate) fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Print the resolved tracking bindings, including blink/breathing roles.
    pub(crate) fn dump(&self, registry: &ParamRegistry) {
        for mapping in &self.mappings {
            let id = registry
                .get(mapping.output_uid)
                .map(|meta| meta.id.as_str())
                .unwrap_or("?");
            diag!(
                "tracking: uid={} id={} input={} range=[{},{}]->[{},{}] blink={} breath={} eye={}",
                mapping.output_uid,
                id,
                mapping.input_index,
                mapping.input_low,
                mapping.input_high,
                mapping.output_low,
                mapping.output_high,
                mapping.use_blinking,
                mapping.use_breathing,
                self.drives_eye(mapping.output_uid)
            );
        }
        let driven: Vec<&str> = registry
            .iter()
            .filter(|meta| self.drives(meta.uid))
            .map(|meta| meta.id.as_str())
            .collect();
        diag!("tracking: driven={}", driven.join(","));
    }

    /// Output uids driven by the two eye-open channels, when present.
    pub(crate) fn eye_targets(&self) -> [Option<u32>; 2] {
        let mut targets = [None; 2];
        for mapping in &self.mappings {
            if mapping.input_index == 2 || mapping.input_index == 3 {
                targets[mapping.input_index - 2] = Some(mapping.output_uid);
            }
        }
        targets
    }

    /// True when a mapping drives one of the two eye-open parameters.
    pub(crate) fn drives_eye(&self, uid: u32) -> bool {
        self.mappings.iter().any(|mapping| {
            mapping.output_uid == uid && (mapping.input_index == 2 || mapping.input_index == 3)
        })
    }

    /// True when a mapping drives the given parameter.
    pub(crate) fn drives(&self, uid: u32) -> bool {
        self.mappings
            .iter()
            .any(|mapping| mapping.output_uid == uid)
    }

    /// How much an idle effect may still act on one parameter this frame.
    pub(crate) fn effect_weight(&self, uid: u32, frame: &TrackingFrame, weight: f32) -> f32 {
        if !frame.active || weight <= 0.0 {
            return 1.0;
        }
        let driven = self.mappings.iter().any(|mapping| {
            mapping.output_uid == uid
                && frame.is_valid(mapping.input_index)
                && frame.value(mapping.input_index).is_finite()
        });
        1.0 - weight.min(1.0) * f32::from(driven)
    }

    /// Add each channel's neutral-relative delta to the parameter's base.
    pub(crate) fn apply(&self, frame: &TrackingFrame, host: &mut ParamHost, weight: f32) {
        self.apply_with_eye_close(frame, host, weight, &[1.0; 12], f32::NEG_INFINITY);
    }

    /// Same drive, but a solved full blink can close default eye mappings all
    /// the way; additive neutral calibration alone leaves them half open.
    pub(crate) fn apply_with_eye_close(
        &self,
        frame: &TrackingFrame,
        host: &mut ParamHost,
        weight: f32,
        raw: &[f32; 12],
        eye_close_raw: f32,
    ) {
        if !frame.active || weight <= 0.0 {
            return;
        }
        let weight = weight.min(1.0);
        for mapping in &self.mappings {
            let index = mapping.input_index;
            let closed = self.snap_eye_close
                && (index == 2 || index == 3)
                && raw.get(index).copied().unwrap_or(1.0) <= eye_close_raw;
            let value = if closed {
                mapping
                    .output_low
                    .clamp(mapping.output_min, mapping.output_max)
            } else {
                let mapped = map_range(
                    frame.value(index),
                    mapping.input_low,
                    mapping.input_high,
                    mapping.output_low,
                    mapping.output_high,
                );
                let base = host.base(mapping.output_uid);
                (base + (mapped - mapping.neutral_output) * weight)
                    .clamp(mapping.output_min, mapping.output_max)
            };
            host.set_scratch(mapping.output_uid, value);
        }
    }
}

fn map_range(value: f32, in_low: f32, in_high: f32, out_low: f32, out_high: f32) -> f32 {
    let span = in_high - in_low;
    if span.abs() < f32::EPSILON {
        return out_low;
    }
    let t = (value - in_low) / span;
    out_low + (out_high - out_low) * t
}

#[cfg(test)]
mod tests;
