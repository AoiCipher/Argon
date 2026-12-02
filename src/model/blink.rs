//! Periodic eye blink. Blink scales the current scratch value of each eye-open
//! parameter instead of writing a fixed value, so tracking and idle motion keep
//! their own neutral level.

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use super::ayagami_host::{ParamHost, ParamRegistry};
use super::bundle::ModelBundle;
use super::tracking::TrackingFrame;

const BLINK_DURATION: f32 = 0.16;
const DELAY_MIN: f32 = 2.0;
const DELAY_SPAN: f32 = 4.0;

#[derive(Debug, Clone)]
pub(crate) struct BlinkState {
    targets: Vec<u32>,
    phase: f32,
    delay: f32,
    blinking: bool,
    tracking_valid: bool,
    seed: u64,
}

impl BlinkState {
    pub(crate) fn new(bundle: &ModelBundle, registry: &ParamRegistry) -> Self {
        let mut targets = Vec::new();
        for group in &bundle.groups {
            if group.name == "EyeBlink" {
                for id in &group.ids {
                    Self::add_target(&mut targets, registry, id);
                }
            }
        }
        for mapping in &bundle.parameters {
            if mapping.use_blinking {
                Self::add_target(&mut targets, registry, &mapping.output);
            }
        }
        // Fallback for models whose sidecar has no EyeBlink group: drive the
        // eye-open parameters the tracking mappings already target.
        if targets.is_empty() {
            for (input, output) in [
                (TrackingFrame::input_index("EyeOpenLeft"), "ParamEyeLOpen"),
                (TrackingFrame::input_index("EyeOpenRight"), "ParamEyeROpen"),
            ] {
                if input.is_some() {
                    Self::add_target(&mut targets, registry, output);
                }
            }
        }
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |elapsed| elapsed.as_nanos() as u64)
            | 1;
        let mut state = Self {
            targets,
            phase: 0.0,
            delay: 0.0,
            blinking: false,
            tracking_valid: false,
            seed,
        };
        state.reset_interval();
        state
    }

    fn add_target(targets: &mut Vec<u32>, registry: &ParamRegistry, id: &str) {
        if let Some(uid) = registry.uid_of(id)
            && !targets.contains(&uid)
        {
            targets.push(uid);
        }
    }

    pub(crate) fn targets(&self) -> &[u32] {
        &self.targets
    }

    #[cfg(test)]
    pub(crate) fn force_blink(&mut self, phase: f32) {
        self.blinking = true;
        self.phase = phase;
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % 10_000) as f32 / 10_000.0
    }

    /// Back to the interval state with a fresh delay, no blink in progress.
    pub(crate) fn reset_interval(&mut self) {
        self.phase = 0.0;
        self.blinking = false;
        self.delay = DELAY_MIN + DELAY_SPAN * self.random();
    }

    pub(crate) fn step(&mut self, dt: f32, can_start: bool, tracked_eyes: bool) {
        if tracked_eyes && !self.tracking_valid {
            self.reset_interval();
        }
        self.tracking_valid = tracked_eyes;
        self.phase += dt;
        if self.blinking {
            if self.phase >= BLINK_DURATION {
                self.reset_interval();
            }
        } else if can_start && self.phase >= self.delay {
            self.blinking = true;
            self.phase = 0.0;
        }
    }

    /// 1.0 while open, dipping to 0.0 at the middle of the blink.
    pub(crate) fn factor(&self) -> f32 {
        if !self.blinking {
            return 1.0;
        }
        let t = (self.phase / BLINK_DURATION).min(1.0);
        1.0 - (std::f32::consts::PI * t).sin()
    }

    pub(crate) fn apply(
        &self,
        host: &mut ParamHost,
        active_keys: &HashSet<u32>,
        weight: impl Fn(u32) -> f32,
    ) {
        for &uid in &self.targets {
            if active_keys.contains(&uid) {
                continue;
            }
            let applied = weight(uid);
            if applied <= 0.0 {
                continue;
            }
            let factor = 1.0 + applied * (self.factor() - 1.0);
            host.set_scratch(uid, host.get(uid) * factor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayagami_render::ParamInfo;
    use std::path::Path;

    fn hiyori_bundle() -> ModelBundle {
        ModelBundle::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/character/hiyori_vts/hiyori.model3.json"),
        )
    }

    fn host() -> ParamHost {
        let params = vec![
            ParamInfo {
                uid: 0,
                id: "ParamAngleX".into(),
                min: -30.0,
                max: 30.0,
                default: 0.0,
            },
            ParamInfo {
                uid: 1,
                id: "ParamEyeLOpen".into(),
                min: 0.0,
                max: 1.9,
                default: 1.9,
            },
            ParamInfo {
                uid: 2,
                id: "ParamEyeROpen".into(),
                min: 0.0,
                max: 1.9,
                default: 1.9,
            },
        ];
        ParamHost::new(params)
    }

    #[test]
    fn hiyori_blink_targets_both_eyes() {
        let bundle = hiyori_bundle();
        let h = host();
        let blink = BlinkState::new(&bundle, h.registry());
        assert_eq!(blink.targets().len(), 2);
        assert!(
            blink
                .targets()
                .contains(&h.registry().uid_of("ParamEyeLOpen").unwrap())
        );
        assert!(
            blink
                .targets()
                .contains(&h.registry().uid_of("ParamEyeROpen").unwrap())
        );
    }

    #[test]
    fn blink_multiplies_current_value_and_skips_keyed_params() {
        let bundle = hiyori_bundle();
        let mut h = host();
        let mut blink = BlinkState::new(&bundle, h.registry());
        let left = h.registry().uid_of("ParamEyeLOpen").unwrap();
        let right = h.registry().uid_of("ParamEyeROpen").unwrap();
        h.begin_frame();

        blink.blinking = true;
        blink.phase = BLINK_DURATION * 0.5;
        assert!(blink.factor() < 0.001, "fully closed at midpoint");
        let keyed: HashSet<u32> = [left].into_iter().collect();
        blink.apply(&mut h, &keyed, |_| 1.0);
        assert_eq!(h.get(left), 1.9, "keyed param untouched");
        assert!(h.get(right) < 0.01, "un-keyed eye closed");
        assert_eq!(h.base(right), 1.9, "blink never writes base");
    }

    #[test]
    fn acquire_starts_a_fresh_interval_with_no_blink() {
        let bundle = hiyori_bundle();
        let h = host();
        let mut blink = BlinkState::new(&bundle, h.registry());
        blink.blinking = true;
        blink.phase = BLINK_DURATION * 0.5;
        blink.reset_interval();
        assert_eq!(blink.factor(), 1.0);
        assert!(blink.delay >= DELAY_MIN);
        for _ in 0..100 {
            blink.step(0.01, true, false);
            assert_eq!(blink.factor(), 1.0, "no blink in the fresh interval");
        }
    }

    #[test]
    fn blink_ends_after_its_duration_and_waits_again() {
        let bundle = hiyori_bundle();
        let h = host();
        let mut blink = BlinkState::new(&bundle, h.registry());
        blink.delay = 0.1;
        blink.step(0.11, true, false);
        assert!(blink.blinking);
        blink.step(BLINK_DURATION * 0.5, false, false);
        assert!(blink.factor() < 0.01);
        blink.step(BLINK_DURATION, false, false);
        assert!(!blink.blinking, "blink returns to the interval state");
        assert_eq!(blink.factor(), 1.0);
    }
}
