use super::*;
use ayagami_render::ParamInfo;
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

const TRACKING_STALE: Duration = Duration::from_millis(500);
const TRACKING_RAMP_IN: Duration = Duration::from_millis(200);
const TRACKING_RAMP_OUT: Duration = Duration::from_millis(500);

impl<C: Clock> TrackingGate<C> {
    fn new(clock: C) -> Self {
        Self::with_durations(clock, TRACKING_STALE, TRACKING_RAMP_IN, TRACKING_RAMP_OUT)
    }
}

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

fn sample_bundle() -> ModelBundle {
    ModelBundle {
        parameters: crate::model::defaults::mappings(),
        ..ModelBundle::default()
    }
}

fn host_from_outputs(bundle: &ModelBundle) -> ParamHost {
    let mut seen = HashSet::new();
    let mut params = Vec::new();
    for mapping in bundle.mappings() {
        if seen.insert(mapping.output.clone()) {
            let eye = mapping.output == "ParamEyeLOpen" || mapping.output == "ParamEyeROpen";
            params.push(ParamInfo {
                uid: params.len() as u32,
                id: mapping.output.clone(),
                min: if eye { 0.0 } else { -100.0 },
                max: if eye { 2.0 } else { 100.0 },
                default: if eye { 1.0 } else { 0.0 },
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
#[ignore = "needs ARGON_TEST_MODEL_DEVELOPER set to a Live2D character folder"]
fn developer_binding_resolves_every_mapping() {
    let path = crate::test_support::developer_model_path();
    let bundle = ModelBundle::load(&path);
    let h = host_from_outputs(&bundle);
    let binding = TrackingBinding::new(&bundle, h.registry());
    let expected = bundle
        .mappings()
        .iter()
        .filter(|mapping| !mapping.input.is_empty())
        .count();
    assert_eq!(binding.active_count(), expected, "{:?}", binding.warnings());
    assert!(binding.warnings().is_empty());
}

#[test]
fn inactive_tracking_keeps_base_preview_pose() {
    let bundle = sample_bundle();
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
    let bundle = sample_bundle();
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
    let bundle = sample_bundle();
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
fn full_blink_closes_default_and_sidecar_eyes() {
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

    let mapping = super::super::bundle::ParamMapping {
        input: "EyeOpenLeft".into(),
        output: "ParamEyeLOpen".into(),
        input_low: 0.0,
        input_high: 1.0,
        output_low: 0.0,
        output_high: 2.0,
        use_blinking: false,
        use_breathing: false,
        smoothing: 0,
    };
    let bundle = ModelBundle {
        parameters: vec![mapping],
        ..ModelBundle::default()
    };
    let mut h = ParamHost::new(vec![ParamInfo {
        uid: 0,
        id: "ParamEyeLOpen".into(),
        min: 0.0,
        max: 2.0,
        default: 1.0,
    }]);
    let binding = TrackingBinding::new(&bundle, h.registry());
    let uid = h.registry().uid_of("ParamEyeLOpen").unwrap();
    h.begin_frame();
    let raw = [0.0; 12];
    binding.apply_with_eye_close(&frame, &mut h, 1.0, &raw, 0.10);
    assert_eq!(h.get(uid), 0.0, "sidecar eyes must close fully");
}

#[test]
fn blink_close_writes_the_model_minimum_not_the_mapping_low() {
    let bundle = ModelBundle {
        parameters: vec![super::super::bundle::ParamMapping {
            input: "EyeOpenLeft".into(),
            output: "ParamEyeLOpen".into(),
            input_low: 0.0,
            input_high: 1.0,
            output_low: 0.2,
            output_high: 1.0,
            use_blinking: false,
            use_breathing: false,
            smoothing: 0,
        }],
        ..ModelBundle::default()
    };
    let params = vec![ParamInfo {
        uid: 0,
        id: "ParamEyeLOpen".into(),
        min: 0.0,
        max: 1.0,
        default: 1.0,
    }];
    let mut h = ParamHost::new(params);
    let binding = TrackingBinding::new(&bundle, h.registry());
    let frame = TrackingFrame {
        active: true,
        eye_open_left: 1.0,
        ..TrackingFrame::default()
    };
    let mut raw = [1.0; 12];
    raw[2] = 0.0;
    h.begin_frame();
    binding.apply_with_eye_close(&frame, &mut h, 1.0, &raw, 0.10);
    assert_eq!(h.get(0), 0.0, "full blink must ignore a sidecar low of 0.2");
}

#[test]
fn sidecar_eyes_match_plain_apply_off_a_blink() {
    let bundle = sample_bundle();
    let mut h = host_from_outputs(&bundle);
    let binding = TrackingBinding::new(&bundle, h.registry());
    for step in 0..240 {
        let frame = TrackingFrame::debug(step as f32 * 0.25);
        let mut raw = [1.0; 12];
        raw[2] = 0.5;
        raw[3] = 0.5;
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
    let mapping = |output: &str| super::super::bundle::ParamMapping {
        input: "Brows".into(),
        output: output.into(),
        input_low: 0.0,
        input_high: 1.0,
        output_low: -1.0,
        output_high: 1.0,
        use_blinking: false,
        use_breathing: false,
        smoothing: 0,
    };
    let bundle = ModelBundle {
        parameters: vec![mapping("ParamBrowLY"), mapping("ParamBrowRY")],
        ..ModelBundle::default()
    };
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
