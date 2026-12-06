//! The single ordered per-frame effect pipeline.
//!
//! Order matters: tracking writes eye-open values first, then blink scales
//! them by the share tracking does not own. Physics runs after every effect.
//! Nothing writes base.

use std::collections::HashSet;

use super::ayagami_host::ParamHost;
use super::blink::BlinkState;
use super::effects::{EffectDebug, EffectMode, EffectModes};
use super::tracking::{TrackingBinding, TrackingStatus};
use super::vowel::MouthShapeState;

#[allow(clippy::too_many_arguments)]
pub(crate) fn drive_effects(
    host: &mut ParamHost,
    binding: &TrackingBinding,
    tracking: &TrackingStatus,
    blink: &mut BlinkState,
    mouth_shape: &mut MouthShapeState,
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

    mouth_shape.apply(host, dt);

    if let Some(debug) = debug {
        let ids = [
            "ParamAngleX",
            "ParamAngleY",
            "ParamAngleZ",
            "ParamBodyAngleX",
        ];
        debug.tick(dt, modes, eyes, || {
            let head = ids.map(|id| {
                host.registry().uid_of(id).map_or(0.0, |uid| {
                    binding.effect_weight(uid, &tracking.frame, tracking.weight)
                })
            });
            let final_eyes = targets.map(|uid| uid.map_or(0.0, |uid| host.get(uid)));
            (
                blink.factor(),
                blink_weights.iter().copied().fold(0.0f32, f32::max),
                final_eyes,
                head,
            )
        });
    }
}

#[cfg(test)]
mod tests;
