//! The single ordered per-frame effect pipeline.
//!
//! Order matters: tracking writes eye-open values first, then blink scales
//! them by the share tracking does not own, then breath adds its oscillation
//! scaled the same way. Physics runs after every effect. Nothing writes base.

use std::collections::HashSet;

use super::ayagami_host::ParamHost;
use super::blink::BlinkState;
use super::breath::BreathState;
use super::effects::{EffectDebug, EffectMode, EffectModes};
use super::tracking::{TrackingBinding, TrackingStatus};

#[allow(clippy::too_many_arguments)]
pub(crate) fn drive_effects(
    host: &mut ParamHost,
    binding: &TrackingBinding,
    tracking: &TrackingStatus,
    blink: &mut BlinkState,
    breath: &mut BreathState,
    active_keys: &HashSet<u32>,
    dt: f32,
    modes: EffectModes,
    debug: Option<&mut EffectDebug>,
) {
    host.begin_frame();
    if let Some(threshold) = (modes.blink == EffectMode::Off).then_some(modes.eye_close_raw()) {
        binding.apply_with_eye_close(
            &tracking.frame,
            host,
            tracking.weight,
            &tracking.raw,
            threshold,
        );
    } else {
        binding.apply(&tracking.frame, host, tracking.weight);
    }

    let eyes = [
        tracking.frame.active && tracking.frame.valid[2],
        tracking.frame.active && tracking.frame.valid[3],
    ];
    let targets = binding.eye_targets();
    let blink_weights = targets.map(|uid| {
        uid.map_or(0.0, |uid| {
            modes.blink_weight(binding.effect_weight(uid, &tracking.frame, tracking.weight))
        })
    });
    if modes.blink != EffectMode::Off {
        let can_start = blink_weights.iter().copied().fold(0.0f32, f32::max) >= 1.0;
        blink.step(dt, can_start, eyes[0] && eyes[1]);
        blink.apply(host, active_keys, |uid| {
            modes.blink_weight(binding.effect_weight(uid, &tracking.frame, tracking.weight))
        });
    }

    if modes.breath != EffectMode::Off {
        breath.step(dt);
        breath.apply(host, active_keys, modes.breath.weight(), |uid| {
            modes.breath_weight(binding.effect_weight(uid, &tracking.frame, tracking.weight))
        });
    }

    if let Some(debug) = debug {
        let ids = [
            "ParamAngleX",
            "ParamAngleY",
            "ParamAngleZ",
            "ParamBodyAngleX",
        ];
        let head = ids.map(|id| {
            host.registry().uid_of(id).map_or(0.0, |uid| {
                binding.effect_weight(uid, &tracking.frame, tracking.weight)
            })
        });
        let final_eyes = targets.map(|uid| uid.map_or(0.0, |uid| host.get(uid)));
        debug.tick(
            dt,
            modes,
            eyes,
            blink_weights.iter().copied().fold(0.0f32, f32::max),
            blink.factor(),
            final_eyes,
            head,
            breath.last_added(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::blink::BlinkState;
    use crate::model::breath::BreathState;
    use crate::model::bundle::{ModelBundle, ParamMapping};
    use crate::model::effects::EffectMode;
    use crate::model::tracking::{TrackingBinding, TrackingFrame};
    use ayagami_render::ParamInfo;
    use std::path::Path;

    fn hiyori_bundle() -> ModelBundle {
        ModelBundle::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/character/hiyori_vts/hiyori.model3.json"),
        )
    }

    fn bundle_with_breath() -> ModelBundle {
        let mut bundle = hiyori_bundle();
        for (input, output) in [
            ("FaceAngleX", "ParamAngleX"),
            ("FaceAngleY", "ParamAngleY"),
            ("FaceAngleZ", "ParamAngleZ"),
            ("FaceAngleX", "ParamBodyAngleX"),
        ] {
            bundle.parameters.push(ParamMapping {
                input: input.into(),
                output: output.into(),
                input_low: -30.0,
                input_high: 30.0,
                output_low: -30.0,
                output_high: 30.0,
                use_blinking: false,
                use_breathing: true,
                smoothing: 0,
            });
        }
        bundle
    }

    fn host() -> ParamHost {
        let ids = [
            "ParamAngleX",
            "ParamAngleY",
            "ParamAngleZ",
            "ParamBodyAngleX",
            "ParamEyeLOpen",
            "ParamEyeROpen",
            "ParamBreath",
        ];
        let params = ids
            .into_iter()
            .enumerate()
            .map(|(uid, id)| ParamInfo {
                uid: uid as u32,
                id: id.into(),
                min: if id == "ParamBreath" { 0.0 } else { -30.0 },
                max: if id == "ParamBreath" { 1.0 } else { 30.0 },
                default: if id == "ParamEyeLOpen" || id == "ParamEyeROpen" {
                    1.0
                } else {
                    0.0
                },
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
    ) -> (ParamHost, BlinkState, BreathState, f32, f32) {
        let mut h = host();
        let binding = TrackingBinding::new(bundle, h.registry());
        let mut blink = BlinkState::new(bundle, h.registry());
        let mut breath = BreathState::new(bundle, h.registry());
        let step = 1.0 / 60.0;
        let mut min_factor: f32 = 1.0;
        let mut max_breath: f32 = 0.0;
        for _ in 0..(seconds / step).round() as usize {
            drive_effects(
                &mut h,
                &binding,
                &status(frame, weight),
                &mut blink,
                &mut breath,
                &HashSet::new(),
                step,
                modes,
                None,
            );
            min_factor = min_factor.min(blink.factor());
            max_breath = max_breath.max(breath.last_added().abs());
        }
        (h, blink, breath, min_factor, max_breath)
    }

    #[test]
    fn auto_tracked_eyes_stay_at_their_neutral_default() {
        let bundle = hiyori_bundle();
        let (h, blink, _, _, _) = run(&bundle, EffectModes::auto(), frame(), 1.0, 20.0);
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
    fn effects_off_leaves_blink_and_breath_states_unmoved() {
        let bundle = hiyori_bundle();
        let (h, blink, breath, min_factor, max_breath) =
            run(&bundle, EffectModes::off(), frame(), 1.0, 20.0);
        assert_eq!(blink.factor(), 1.0);
        assert_eq!(breath.last_added(), 0.0);
        assert_eq!(min_factor, 1.0);
        assert_eq!(max_breath, 0.0);
        let breath_uid = h.registry().uid_of("ParamBreath").unwrap();
        assert_eq!(h.get(breath_uid), 0.0);
    }

    #[test]
    fn invalid_eye_channels_let_blink_take_over() {
        let bundle = hiyori_bundle();
        let mut frame = frame();
        frame.valid[2] = false;
        frame.valid[3] = false;
        let (_, _, _, min_factor, _) = run(&bundle, EffectModes::auto(), frame, 1.0, 8.0);
        assert!(min_factor < 1.0, "invalid eye channels must let blink run");
    }

    #[test]
    fn partial_tracking_weight_scales_only_the_neutral_relative_delta() {
        let bundle = hiyori_bundle();
        let mut h = host();
        let binding = TrackingBinding::new(&bundle, h.registry());
        let mut blink = BlinkState::new(&bundle, h.registry());
        let mut breath = BreathState::new(&bundle, h.registry());
        let left = h.registry().uid_of("ParamEyeLOpen").unwrap();
        let angle = h.registry().uid_of("ParamAngleX").unwrap();
        drive_effects(
            &mut h,
            &binding,
            &status(frame(), 0.5),
            &mut blink,
            &mut breath,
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
    fn breath_leaves_tracked_head_channels_alone_but_keeps_param_breath() {
        let bundle = bundle_with_breath();
        let mut moved = frame();
        moved.face_angle_y = 10.0;
        moved.face_angle_z = 10.0;
        let (h, _, breath, _, _) = run(&bundle, EffectModes::auto(), moved, 1.0, 1.0);
        for id in [
            "ParamAngleX",
            "ParamAngleY",
            "ParamAngleZ",
            "ParamBodyAngleX",
        ] {
            let uid = h.registry().uid_of(id).unwrap();
            assert!((h.get(uid) - 10.0).abs() < 0.001, "{id} got {}", h.get(uid));
        }
        let breath_uid = h.registry().uid_of("ParamBreath").unwrap();
        assert!(h.get(breath_uid).abs() > 0.01, "ParamBreath still moves");
        assert_eq!(breath.channels().count(), 5);
    }

    #[test]
    fn mode_off_and_always_apply_regardless_of_tracking() {
        let bundle = hiyori_bundle();
        let (off, _, _, _, _) = run(&bundle, EffectModes::off(), frame(), 1.0, 8.0);
        let eye = off.registry().uid_of("ParamEyeLOpen").unwrap();
        let breath_uid = off.registry().uid_of("ParamBreath").unwrap();
        assert_eq!(off.get(eye), 1.0);
        assert_eq!(off.get(breath_uid), 0.0);

        let modes = EffectModes::headless(EffectMode::Always, EffectMode::Always);
        let (_, _, _, min_factor, max_breath) = run(&bundle, modes, frame(), 1.0, 8.0);
        assert!(min_factor < 1.0, "always must blink while tracked");
        assert!(max_breath > 0.01, "always breathes");
    }

    #[test]
    fn active_keys_skip_blink_and_breath() {
        let bundle = hiyori_bundle();
        let mut h = host();
        let binding = TrackingBinding::new(&bundle, h.registry());
        let mut blink = BlinkState::new(&bundle, h.registry());
        let mut breath = BreathState::new(&bundle, h.registry());
        let eye = h.registry().uid_of("ParamEyeLOpen").unwrap();
        let breath_uid = h.registry().uid_of("ParamBreath").unwrap();
        let keys: HashSet<u32> = [eye, breath_uid].into_iter().collect();

        blink.force_blink(0.08);
        drive_effects(
            &mut h,
            &binding,
            &status(frame(), 1.0),
            &mut blink,
            &mut breath,
            &keys,
            0.0,
            EffectModes::auto(),
            None,
        );
        assert!((h.get(eye) - 1.0).abs() < 0.01);
        assert_eq!(h.get(breath_uid), 0.0);
    }

    #[test]
    fn each_frame_starts_from_the_mapped_value() {
        let bundle = hiyori_bundle();
        let mut h = host();
        let binding = TrackingBinding::new(&bundle, h.registry());
        let mut blink = BlinkState::new(&bundle, h.registry());
        let mut breath = BreathState::new(&bundle, h.registry());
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
            &mut breath,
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
            &mut breath,
            &HashSet::new(),
            0.0,
            EffectModes::auto(),
            None,
        );
        assert!((h.get(eye) - 1.0).abs() < 0.01);
    }
}
