use super::*;
use crate::model::blink::BlinkState;
use crate::model::bundle::ModelBundle;
use crate::model::effects::EffectMode;
use crate::model::tracking::{TrackingBinding, TrackingFrame};
use crate::model::vowel::MouthShapeState;
use ayagami_render::ParamInfo;

fn hiyori_bundle() -> Option<ModelBundle> {
    crate::model::character_asset("hiyori_vts/hiyori.model3.json")
        .map(|path| ModelBundle::load(&path))
}

fn host() -> ParamHost {
    let ids = [
        "ParamAngleX",
        "ParamAngleY",
        "ParamAngleZ",
        "ParamBodyAngleX",
        "ParamEyeLOpen",
        "ParamEyeROpen",
    ];
    let params = ids
        .into_iter()
        .enumerate()
        .map(|(uid, id)| {
            let eye = id == "ParamEyeLOpen" || id == "ParamEyeROpen";
            ParamInfo {
                uid: uid as u32,
                id: id.into(),
                min: if eye { 0.0 } else { -30.0 },
                max: if eye { 2.0 } else { 30.0 },
                default: if eye { 1.0 } else { 0.0 },
            }
        })
        .collect();
    ParamHost::new(params)
}

fn frame() -> TrackingFrame {
    TrackingFrame {
        active: true,
        face_angle_x: 10.0,
        eye_open_left: 1.0,
        eye_open_right: 1.0,
        ..TrackingFrame::default()
    }
}

fn status(frame: TrackingFrame, weight: f32) -> TrackingStatus {
    TrackingStatus {
        frame,
        weight,
        active: true,
        raw: [1.0; 12],
    }
}

fn run(
    bundle: &ModelBundle,
    modes: EffectModes,
    frame: TrackingFrame,
    weight: f32,
    seconds: f32,
) -> (ParamHost, BlinkState, f32) {
    let mut h = host();
    let binding = TrackingBinding::new(bundle, h.registry());
    let mut blink = BlinkState::new(bundle, h.registry());
    let step = 1.0 / 60.0;
    let mut min_factor: f32 = 1.0;
    for _ in 0..(seconds / step).round() as usize {
        drive_effects(
            &mut h,
            &binding,
            &status(frame, weight),
            &mut blink,
            &mut MouthShapeState::default(),
            &HashSet::new(),
            step,
            modes,
            None,
        );
        min_factor = min_factor.min(blink.factor());
    }
    (h, blink, min_factor)
}

#[test]
fn auto_tracked_eyes_stay_at_their_neutral_default() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let (h, blink, _) = run(&bundle, EffectModes::auto(), frame(), 1.0, 20.0);
    assert_eq!(
        blink.factor(),
        1.0,
        "auto must not blink while eyes are tracked"
    );
    let left = h.registry().uid_of("ParamEyeLOpen").unwrap();
    let right = h.registry().uid_of("ParamEyeROpen").unwrap();
    assert!((h.get(left) - 1.0).abs() < 0.001, "left {}", h.get(left));
    assert!((h.get(right) - 1.0).abs() < 0.001, "right {}", h.get(right));
}

#[test]
fn detected_full_blink_closes_eyes_when_blink_is_off() {
    let mapping = |input: &str, output: &str| crate::model::bundle::ParamMapping {
        input: input.into(),
        output: output.into(),
        input_low: 0.0,
        input_high: 1.0,
        output_low: 0.0,
        output_high: 1.0,
        use_blinking: false,
        use_breathing: false,
        smoothing: 0,
    };
    let bundle = ModelBundle {
        parameters: vec![
            mapping("EyeOpenLeft", "ParamEyeLOpen"),
            mapping("EyeOpenRight", "ParamEyeROpen"),
        ],
        ..ModelBundle::default()
    };
    let mut h = host();
    let binding = TrackingBinding::new(&bundle, h.registry());
    let mut blink = BlinkState::new(&bundle, h.registry());
    // With blink off, a detected full blink comes from the raw tracking path.
    let mut frame = frame();
    frame.eye_open_left = 0.4;
    frame.eye_open_right = 0.4;
    let mut status = status(frame, 1.0);
    status.raw[2] = 0.0;
    status.raw[3] = 0.0;
    drive_effects(
        &mut h,
        &binding,
        &status,
        &mut blink,
        &mut MouthShapeState::default(),
        &HashSet::new(),
        0.0,
        EffectModes::off(),
        None,
    );
    let left = h.registry().uid_of("ParamEyeLOpen").unwrap();
    let right = h.registry().uid_of("ParamEyeROpen").unwrap();
    assert_eq!(h.get(left), 0.0, "detected full blink closes both eyes");
    assert_eq!(h.get(right), 0.0, "both eyes close");
}

#[test]
fn effects_off_leaves_blink_state_unmoved() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let (h, blink, min_factor) = run(&bundle, EffectModes::off(), frame(), 1.0, 20.0);
    assert_eq!(blink.factor(), 1.0);
    assert_eq!(min_factor, 1.0);
    let eye = h.registry().uid_of("ParamEyeLOpen").unwrap();
    assert_eq!(h.get(eye), 1.0);
}

#[test]
fn invalid_eye_channels_let_blink_take_over() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let mut frame = frame();
    frame.valid[2] = false;
    frame.valid[3] = false;
    let (_, _, min_factor) = run(&bundle, EffectModes::auto(), frame, 1.0, 8.0);
    assert!(min_factor < 1.0, "invalid eye channels must let blink run");
}

#[test]
fn partial_tracking_weight_scales_only_the_neutral_relative_delta() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let mut h = host();
    let binding = TrackingBinding::new(&bundle, h.registry());
    let mut blink = BlinkState::new(&bundle, h.registry());
    let left = h.registry().uid_of("ParamEyeLOpen").unwrap();
    let angle = h.registry().uid_of("ParamAngleX").unwrap();
    drive_effects(
        &mut h,
        &binding,
        &status(frame(), 0.5),
        &mut blink,
        &mut MouthShapeState::default(),
        &HashSet::new(),
        0.0,
        EffectModes::auto(),
        None,
    );
    assert!(
        (h.get(left) - 1.0).abs() < 0.01,
        "neutral eye {}",
        h.get(left)
    );
    assert!(
        (h.get(angle) - 5.0).abs() < 0.01,
        "half weight gives half the head delta, got {}",
        h.get(angle)
    );
}

#[test]
fn mode_off_and_always_apply_regardless_of_tracking() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let (off, _, _) = run(&bundle, EffectModes::off(), frame(), 1.0, 8.0);
    let eye = off.registry().uid_of("ParamEyeLOpen").unwrap();
    assert_eq!(off.get(eye), 1.0);

    let modes = EffectModes::headless(EffectMode::Always);
    let (_, _, min_factor) = run(&bundle, modes, frame(), 1.0, 8.0);
    assert!(min_factor < 1.0, "always must blink while tracked");
}

#[test]
fn active_keys_skip_blink() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let mut h = host();
    let binding = TrackingBinding::new(&bundle, h.registry());
    let mut blink = BlinkState::new(&bundle, h.registry());
    let eye = h.registry().uid_of("ParamEyeLOpen").unwrap();
    let keys: HashSet<u32> = [eye].into_iter().collect();

    blink.force_blink(0.08);
    drive_effects(
        &mut h,
        &binding,
        &status(frame(), 1.0),
        &mut blink,
        &mut MouthShapeState::default(),
        &keys,
        0.0,
        EffectModes::auto(),
        None,
    );
    assert!((h.get(eye) - 1.0).abs() < 0.01);
}

#[test]
fn each_frame_starts_from_the_mapped_value() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let mut h = host();
    let binding = TrackingBinding::new(&bundle, h.registry());
    let mut blink = BlinkState::new(&bundle, h.registry());
    let eye = h.registry().uid_of("ParamEyeLOpen").unwrap();
    let mut invalid = frame();
    invalid.valid[2] = false;
    invalid.valid[3] = false;
    blink.force_blink(0.08);
    drive_effects(
        &mut h,
        &binding,
        &status(invalid, 1.0),
        &mut blink,
        &mut MouthShapeState::default(),
        &HashSet::new(),
        0.0,
        EffectModes::auto(),
        None,
    );
    assert!(h.get(eye) < 0.01, "mid-blink closes the eye");
    blink.reset_interval();
    drive_effects(
        &mut h,
        &binding,
        &status(invalid, 1.0),
        &mut blink,
        &mut MouthShapeState::default(),
        &HashSet::new(),
        0.0,
        EffectModes::auto(),
        None,
    );
    assert!((h.get(eye) - 1.0).abs() < 0.01);
}
