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
    /// Deterministic synthetic frame for `debug tracking`. Each channel
    /// stays inside the range the sidecar mappings expect, so a 60-second run
    /// exercises every effect without a camera.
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
pub(crate) const TRACKING_STALE: Duration = Duration::from_millis(500);
/// Time spent blending into live tracking.
pub(crate) const TRACKING_RAMP_IN: Duration = Duration::from_millis(200);
/// Time spent blending back to idle after tracking is lost.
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
mod tests {
    use super::*;
    use ayagami_render::ParamInfo;
    use std::cell::Cell;
    use std::collections::HashSet;
    use std::path::Path;
    use std::rc::Rc;

    #[derive(Clone)]
    struct FakeClock {
        now: Rc<Cell<Instant>>,
    }

    impl FakeClock {
        fn new() -> Self {
            Self {
                now: Rc::new(Cell::new(Instant::now())),
            }
        }

        fn advance(&self, duration: Duration) {
            self.now.set(self.now.get() + duration);
        }

        fn instant(&self) -> Instant {
            self.now.get()
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Instant {
            self.instant()
        }
    }

    fn hiyori_bundle() -> ModelBundle {
        ModelBundle::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/character/hiyori_vts/hiyori.model3.json"),
        )
    }

    fn host_from_outputs(bundle: &ModelBundle) -> ParamHost {
        let mut seen = HashSet::new();
        let mut params = Vec::new();
        for mapping in &bundle.parameters {
            if seen.insert(mapping.output.clone()) {
                params.push(ParamInfo {
                    uid: params.len() as u32,
                    id: mapping.output.clone(),
                    min: -100.0,
                    max: 100.0,
                    default: 0.0,
                });
            }
        }
        ParamHost::new(params)
    }

    #[test]
    fn debug_frame_is_active_and_in_range() {
        for step in 0..120 {
            let frame = TrackingFrame::debug(step as f32 * 0.5);
            assert!(frame.active);
            for value in [
                frame.brow_left_y,
                frame.brow_right_y,
                frame.eye_open_left,
                frame.eye_open_right,
                frame.mouth_open,
                frame.mouth_smile,
            ] {
                assert!(
                    (0.0..=1.0).contains(&value),
                    "debug channel out of range: {value}"
                );
            }
            assert!(frame.face_angle_x.abs() <= 30.0);
            assert!(frame.face_angle_y.abs() <= 30.0);
            assert!(frame.face_angle_z.abs() <= 30.0);
        }
    }

    #[test]
    fn known_inputs_resolve_and_unknown_do_not() {
        assert_eq!(TrackingFrame::input_index("FaceAngleX"), Some(6));
        assert_eq!(TrackingFrame::input_index("MouthX"), Some(11));
        assert_eq!(
            TrackingFrame::input_index("Brows"),
            Some(TrackingFrame::BROWS_MEAN)
        );
        assert_eq!(TrackingFrame::input_index("EyeLeftX"), Some(4));
        assert_eq!(TrackingFrame::input_index("EyeLeftY"), Some(5));
        assert_eq!(TrackingFrame::input_index("NotAChannel"), None);
    }

    #[test]
    fn map_range_is_linear_and_handles_zero_span() {
        assert_eq!(map_range(0.0, -30.0, 30.0, -20.0, 20.0), 0.0);
        assert_eq!(map_range(30.0, -30.0, 30.0, -20.0, 20.0), 20.0);
        assert_eq!(map_range(5.0, 5.0, 5.0, 2.0, 9.0), 2.0);
    }

    #[test]
    fn hiyori_binding_resolves_all_mappings() {
        let bundle = hiyori_bundle();
        let h = host_from_outputs(&bundle);
        let binding = TrackingBinding::new(&bundle, h.registry());
        assert_eq!(binding.active_count(), 21, "{:?}", binding.warnings());
        assert!(binding.warnings().is_empty());
    }

    #[test]
    fn inactive_tracking_keeps_base_preview_pose() {
        let bundle = hiyori_bundle();
        let mut h = host_from_outputs(&bundle);
        let binding = TrackingBinding::new(&bundle, h.registry());
        let angle = h.registry().uid_of("ParamAngleX").unwrap();
        h.set_base(angle, 9.0);
        h.begin_frame();

        binding.apply(&TrackingFrame::default(), &mut h, 1.0);
        assert_eq!(h.get(angle), 9.0, "inactive tracking must not drive params");

        let frame = TrackingFrame {
            active: true,
            face_angle_x: 30.0,
            ..TrackingFrame::default()
        };
        binding.apply(&frame, &mut h, 1.0);
        assert_eq!(
            h.get(angle),
            39.0,
            "FaceAngleX keeps the preview base as its neutral offset"
        );
    }

    #[test]
    fn eye_mappings_are_discoverable() {
        let bundle = hiyori_bundle();
        let h = host_from_outputs(&bundle);
        let binding = TrackingBinding::new(&bundle, h.registry());
        assert!(binding.warnings().is_empty());
        let eye = h.registry().uid_of("ParamEyeLOpen").unwrap();
        assert!(binding.drives_eye(eye));
        assert!(binding.drives(eye));
        assert!(!binding.drives(u32::MAX - 1));
    }

    #[test]
    fn fresh_sample_ramps_in_over_the_configured_time() {
        let clock = FakeClock::new();
        let mut gate = TrackingGate::new(clock.clone());
        gate.set(Some(TrackingSample {
            frame: TrackingFrame {
                active: true,
                face_angle_x: 30.0,
                ..TrackingFrame::default()
            },
            timestamp: clock.instant(),
            sequence: 1,
            solve_us: 42,
            solved: true,
            raw: [0.0; 12],
            filtered: [0.0; 12],
            eye_ratio: 0.56,
            gate_stats: Default::default(),
        }));
        let start = gate.step(0.0);
        assert!(start.active);
        assert_eq!(start.weight, 0.0);

        let half = TRACKING_RAMP_IN.as_secs_f32() * 0.5;
        let status = gate.step(half);
        assert!(status.frame.active);
        assert!(
            (status.weight - 0.5).abs() < 1e-6,
            "weight={}",
            status.weight
        );

        let status = gate.step(half);
        assert!(
            (status.weight - 1.0).abs() < 1e-6,
            "weight={}",
            status.weight
        );
    }

    #[test]
    fn tracking_moves_between_solves() {
        let clock = FakeClock::new();
        let mut gate = TrackingGate::new(clock.clone());
        let sample = |sequence, face_angle_x, solve_us| TrackingSample {
            frame: TrackingFrame {
                active: true,
                face_angle_x,
                ..TrackingFrame::default()
            },
            timestamp: clock.instant(),
            sequence,
            solve_us,
            solved: solve_us > 0,
            raw: [0.0; 12],
            filtered: [0.0; 12],
            eye_ratio: 0.56,
            gate_stats: Default::default(),
        };
        gate.set(Some(sample(1, 0.0, 42)));
        assert!((gate.step(0.025).frame.face_angle_x).abs() < 1e-6);
        clock.advance(Duration::from_millis(50));
        gate.set(Some(sample(2, 20.0, 42)));
        clock.advance(Duration::from_millis(10));
        gate.set(Some(sample(3, 20.0, 0)));

        let first = gate.step(0.025).frame.face_angle_x;
        assert!(first > 0.0 && first < 20.0, "angle={first}");
        let second = gate.step(0.025).frame.face_angle_x;
        assert!(second > first && second < 20.0, "{first} -> {second}");
        for _ in 0..10 {
            gate.step(0.025);
        }
        assert!((gate.step(0.025).frame.face_angle_x - 20.0).abs() < 0.1);
    }

    #[test]
    fn invalid_channels_take_the_new_solve_without_easing() {
        let clock = FakeClock::new();
        let mut gate = TrackingGate::new(clock.clone());
        let sample = |sequence, frame| TrackingSample {
            frame,
            timestamp: clock.instant(),
            sequence,
            solve_us: 42,
            solved: true,
            raw: [0.0; 12],
            filtered: [0.0; 12],
            eye_ratio: 0.56,
            gate_stats: Default::default(),
        };
        let mut valid = [true; 12];
        gate.set(Some(sample(
            1,
            TrackingFrame {
                active: true,
                eye_right_x: 0.5,
                ..TrackingFrame::default()
            },
        )));
        assert!((gate.step(0.025).frame.eye_right_x - 0.5).abs() < 1e-6);

        clock.advance(Duration::from_millis(50));
        valid[4] = false;
        let mut values = [0.0; 12];
        values[4] = 0.25;
        gate.set(Some(sample(
            2,
            TrackingFrame::from_channels_with_valid(values, valid),
        )));
        let frame = gate.step(0.025).frame;
        assert!((frame.eye_right_x - 0.25).abs() < 1e-6);
        assert!(!frame.valid[4]);
    }

    #[test]
    fn centre_crossing_stays_monotone_for_head_and_eyes() {
        let clock = FakeClock::new();
        let mut gate = TrackingGate::new(clock.clone());
        let sample = |sequence, face_angle_x, eye_right_y| TrackingSample {
            frame: TrackingFrame {
                active: true,
                face_angle_x,
                eye_right_y,
                ..TrackingFrame::default()
            },
            timestamp: clock.instant(),
            sequence,
            solve_us: 42,
            solved: true,
            raw: [0.0; 12],
            filtered: [0.0; 12],
            eye_ratio: 0.56,
            gate_stats: Default::default(),
        };

        gate.set(Some(sample(1, -10.0, -0.4)));
        let mut previous = gate.step(0.025).frame;
        assert!((previous.face_angle_x + 10.0).abs() < 1e-6);
        assert!((previous.eye_right_y + 0.4).abs() < 1e-6);

        clock.advance(Duration::from_millis(50));
        gate.set(Some(sample(2, 0.0, 0.0)));
        gate.set(Some(sample(2, 0.0, 0.0)));
        for _ in 0..4 {
            let current = gate.step(0.025).frame;
            assert!(current.face_angle_x > previous.face_angle_x);
            assert!(current.eye_right_y > previous.eye_right_y);
            assert!(current.face_angle_x <= 0.0);
            assert!(current.eye_right_y <= 0.0);
            previous = current;
        }

        clock.advance(Duration::from_millis(25));
        gate.set(Some(sample(3, 10.0, 0.4)));
        for _ in 0..4 {
            let current = gate.step(0.025).frame;
            assert!(current.face_angle_x > previous.face_angle_x);
            assert!(current.eye_right_y > previous.eye_right_y);
            assert!(current.face_angle_x < 10.0);
            assert!(current.eye_right_y < 0.4);
            previous = current;
        }
    }

    #[test]
    fn stale_sample_ramps_back_to_idle() {
        let clock = FakeClock::new();
        let mut gate = TrackingGate::new(clock.clone());
        gate.set(Some(TrackingSample {
            frame: TrackingFrame::debug(0.0),
            timestamp: clock.instant(),
            sequence: 2,
            solve_us: 42,
            solved: true,
            raw: [0.0; 12],
            filtered: [0.0; 12],
            eye_ratio: 0.56,
            gate_stats: Default::default(),
        }));
        for _ in 0..10 {
            gate.step(TRACKING_RAMP_IN.as_secs_f32() * 0.1);
        }
        assert!((gate.step(0.0).weight - 1.0).abs() < 1e-6);

        clock.advance(TRACKING_STALE + Duration::from_millis(1));
        gate.set(None);
        assert!(
            !gate.step(0.0).active,
            "stale sample must not drive the model"
        );

        let status = gate.step(TRACKING_RAMP_OUT.as_secs_f32() * 0.5);
        assert!(status.frame.active, "last frame is held while fading out");
        assert!(
            (status.weight - 0.5).abs() < 1e-6,
            "weight={}",
            status.weight
        );
        assert_eq!(gate.step(TRACKING_RAMP_OUT.as_secs_f32() * 0.5).weight, 0.0);
    }

    #[test]
    fn published_loss_fades_out_while_holding_the_last_pose() {
        let clock = FakeClock::new();
        let mut gate = TrackingGate::new(clock.clone());
        let sample = |sequence, frame: TrackingFrame| TrackingSample {
            frame,
            timestamp: clock.instant(),
            sequence,
            solve_us: 42,
            solved: true,
            raw: [0.0; 12],
            filtered: [0.0; 12],
            eye_ratio: 0.56,
            gate_stats: Default::default(),
        };
        gate.set(Some(sample(
            1,
            TrackingFrame {
                active: true,
                face_angle_x: 30.0,
                ..TrackingFrame::default()
            },
        )));
        for _ in 0..10 {
            gate.step(TRACKING_RAMP_IN.as_secs_f32() * 0.1);
        }
        clock.advance(Duration::from_millis(33));
        gate.set(Some(sample(2, TrackingFrame::default())));

        let lost = gate.step(0.0);
        assert!(!lost.active);
        assert!((lost.frame.face_angle_x - 30.0).abs() < 1e-6);
        let half = gate.step(TRACKING_RAMP_OUT.as_secs_f32() * 0.5);
        assert!((half.weight - 0.5).abs() < 1e-6);
        assert!((half.frame.face_angle_x - 30.0).abs() < 1e-6);
        assert_eq!(gate.step(TRACKING_RAMP_OUT.as_secs_f32() * 0.5).weight, 0.0);
    }

    #[test]
    fn partial_weight_scales_the_neutral_relative_delta() {
        let bundle = hiyori_bundle();
        let mut h = host_from_outputs(&bundle);
        let binding = TrackingBinding::new(&bundle, h.registry());
        let angle = h.registry().uid_of("ParamAngleX").unwrap();
        h.set_base(angle, 9.0);
        h.begin_frame();

        let frame = TrackingFrame {
            active: true,
            face_angle_x: 30.0,
            ..TrackingFrame::default()
        };
        binding.apply(&frame, &mut h, 0.5);
        assert!(
            (h.get(angle) - 24.0).abs() < 0.01,
            "expected half of the neutral-relative delta, got {}",
            h.get(angle)
        );
    }

    #[test]
    fn default_eyes_close_fully_but_sidecar_eyes_do_not() {
        let bundle = ModelBundle::default();
        let ids = ["ParamEyeLOpen", "ParamEyeROpen"];
        let params = ids
            .into_iter()
            .enumerate()
            .map(|(uid, id)| ParamInfo {
                uid: uid as u32,
                id: id.into(),
                min: 0.0,
                max: 2.0,
                default: 1.0,
            })
            .collect();
        let mut h = ParamHost::new(params);
        let binding = TrackingBinding::new(&bundle, h.registry());
        let frame = TrackingFrame {
            active: true,
            eye_open_left: 0.88,
            eye_open_right: 0.91,
            ..TrackingFrame::default()
        };
        let mut raw = [1.0; 12];
        raw[2] = 0.03;
        raw[3] = 0.06;
        h.begin_frame();
        binding.apply_with_eye_close(&frame, &mut h, 1.0, &raw, 0.10);
        for id in ids {
            let uid = h.registry().uid_of(id).unwrap();
            assert_eq!(h.get(uid), 0.0, "{id} should close fully");
        }

        let bundle = hiyori_bundle();
        let mut h = host_from_outputs(&bundle);
        let binding = TrackingBinding::new(&bundle, h.registry());
        let uid = h.registry().uid_of("ParamEyeLOpen").unwrap();
        h.begin_frame();
        let raw = [0.0; 12];
        binding.apply_with_eye_close(&frame, &mut h, 1.0, &raw, 0.10);
        let snapped = h.get(uid);
        h.begin_frame();
        binding.apply(&frame, &mut h, 1.0);
        assert_eq!(snapped, h.get(uid), "sidecar mappings must stay unchanged");
    }

    #[test]
    fn sidecar_eyes_match_plain_apply_for_every_frame() {
        let bundle = hiyori_bundle();
        let mut h = host_from_outputs(&bundle);
        let binding = TrackingBinding::new(&bundle, h.registry());
        for step in 0..240 {
            let frame = TrackingFrame::debug(step as f32 * 0.25);
            let mut raw = [1.0; 12];
            raw[2] = 0.01;
            raw[3] = 0.02;
            h.begin_frame();
            binding.apply(&frame, &mut h, 1.0);
            let plain: Vec<_> = (0..h.registry().len() as u32)
                .map(|uid| h.get(uid))
                .collect();
            h.begin_frame();
            binding.apply_with_eye_close(&frame, &mut h, 1.0, &raw, 0.10);
            let snapped: Vec<_> = (0..h.registry().len() as u32)
                .map(|uid| h.get(uid))
                .collect();
            assert_eq!(plain, snapped, "frame {step}");
        }
    }

    #[test]
    fn brows_input_drives_both_brows_from_the_mean() {
        let bundle = ModelBundle::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/character/NaraXZ/NaraXZ.model3.json"),
        );
        let mut h = host_from_outputs(&bundle);
        let binding = TrackingBinding::new(&bundle, h.registry());
        assert!(!binding.warnings().iter().any(|w| w.contains("''")));
        h.begin_frame();

        let frame = TrackingFrame {
            active: true,
            brow_left_y: 0.8,
            brow_right_y: 0.4,
            ..TrackingFrame::default()
        };
        binding.apply(&frame, &mut h, 1.0);
        for id in ["ParamBrowLY", "ParamBrowRY"] {
            let uid = h.registry().uid_of(id).unwrap();
            assert!((h.get(uid) - 0.2).abs() < 0.01, "{id}={}", h.get(uid));
        }
    }

    #[test]
    fn unsupported_inputs_warn_once_per_name() {
        let bundle = ModelBundle {
            parameters: vec![
                super::super::bundle::ParamMapping {
                    input: "Bogus".into(),
                    output: "ParamAngleX".into(),
                    input_low: 0.0,
                    input_high: 1.0,
                    output_low: 0.0,
                    output_high: 1.0,
                    use_blinking: false,
                    use_breathing: false,
                    smoothing: 0,
                },
                super::super::bundle::ParamMapping {
                    input: "Bogus".into(),
                    output: "ParamAngleY".into(),
                    input_low: 0.0,
                    input_high: 1.0,
                    output_low: 0.0,
                    output_high: 1.0,
                    use_blinking: false,
                    use_breathing: false,
                    smoothing: 0,
                },
            ],
            ..ModelBundle::default()
        };
        let h = ParamHost::new(vec![
            ayagami_render::ParamInfo {
                uid: 0,
                id: "ParamAngleX".into(),
                min: -100.0,
                max: 100.0,
                default: 0.0,
            },
            ayagami_render::ParamInfo {
                uid: 1,
                id: "ParamAngleY".into(),
                min: -100.0,
                max: 100.0,
                default: 0.0,
            },
        ]);
        let binding = TrackingBinding::new(&bundle, h.registry());
        assert_eq!(binding.warnings().len(), 1, "{:?}", binding.warnings());
    }
}
