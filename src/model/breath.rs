//! Breathing adds its oscillation to the current scratch value. Each channel
//! is scaled by the effect mode and by how much tracking already owns it, so
//! head angles stop swaying while the face is tracked.

use std::collections::HashSet;

use super::ayagami_host::{ParamHost, ParamRegistry};
use super::bundle::ModelBundle;

const BREATH_PERIOD: f32 = 4.0;

#[derive(Debug, Clone)]
struct Channel {
    uid: u32,
    amplitude: f32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct BreathState {
    channels: Vec<Channel>,
    phase: f32,
    last_added: f32,
}

impl BreathState {
    pub(crate) fn new(bundle: &ModelBundle, registry: &ParamRegistry) -> Self {
        let mut channels: Vec<Channel> = Vec::new();
        let mut add = |id: &str| {
            if let Some(uid) = registry.uid_of(id)
                && !channels.iter().any(|channel| channel.uid == uid)
                && let Some(meta) = registry.get(uid)
            {
                channels.push(Channel {
                    uid,
                    amplitude: (meta.max - meta.min) * 0.3,
                });
            }
        };
        add("ParamBreath");
        for mapping in &bundle.parameters {
            if mapping.use_breathing {
                add(&mapping.output);
            }
        }
        Self {
            channels,
            phase: 0.0,
            last_added: 0.0,
        }
    }

    pub(crate) fn channels(&self) -> impl Iterator<Item = u32> + '_ {
        self.channels.iter().map(|channel| channel.uid)
    }

    pub(crate) fn kept_count(&self) -> usize {
        self.channels.len()
    }

    pub(crate) fn step(&mut self, dt: f32) {
        self.phase = (self.phase + dt) % BREATH_PERIOD;
    }

    fn wave(&self) -> f32 {
        (2.0 * std::f32::consts::PI * self.phase / BREATH_PERIOD).sin()
    }

    pub(crate) fn last_added(&self) -> f32 {
        self.last_added
    }

    pub(crate) fn apply(
        &mut self,
        host: &mut ParamHost,
        active_keys: &HashSet<u32>,
        weight: f32,
        effect: impl Fn(u32) -> f32,
    ) {
        self.last_added = 0.0;
        let wave = self.wave();
        for channel in &self.channels {
            if active_keys.contains(&channel.uid) {
                continue;
            }
            let added = channel.amplitude * wave * weight * effect(channel.uid);
            host.set_scratch(channel.uid, host.get(channel.uid) + added);
            self.last_added += added;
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
                id: "ParamBreath".into(),
                min: 0.0,
                max: 1.0,
                default: 0.0,
            },
            ParamInfo {
                uid: 1,
                id: "ParamEyeLOpen".into(),
                min: 0.0,
                max: 1.9,
                default: 1.0,
            },
        ];
        ParamHost::new(params)
    }

    #[test]
    fn hiyori_keeps_param_breath() {
        let bundle = hiyori_bundle();
        let h = host();
        let breath = BreathState::new(&bundle, h.registry());
        assert_eq!(breath.kept_count(), 1);
        let breath_uid = h.registry().uid_of("ParamBreath").unwrap();
        assert_eq!(breath.channels().collect::<Vec<_>>(), vec![breath_uid]);
    }

    #[test]
    fn breath_adds_a_scaled_oscillation_and_skips_keyed_params() {
        let bundle = hiyori_bundle();
        let mut h = host();
        let mut breath = BreathState::new(&bundle, h.registry());
        let uid = h.registry().uid_of("ParamBreath").unwrap();
        h.begin_frame();

        breath.phase = BREATH_PERIOD * 0.25;
        breath.apply(&mut h, &HashSet::new(), 1.0, |_| 1.0);
        assert!((h.get(uid) - 0.3).abs() < 0.001, "inhale adds 0.3");
        assert!((breath.last_added() - 0.3).abs() < 0.001);

        breath.phase = BREATH_PERIOD * 0.75;
        breath.apply(&mut h, &HashSet::new(), 0.5, |_| 0.5);
        assert!((h.get(uid) - 0.225).abs() < 0.001, "exhale scaled twice");

        let keyed: HashSet<u32> = [uid].into_iter().collect();
        breath.apply(&mut h, &keyed, 1.0, |_| 1.0);
        assert!((h.get(uid) - 0.225).abs() < 0.001, "keyed param untouched");
    }

    #[test]
    fn breath_does_not_touch_other_parameters() {
        let bundle = hiyori_bundle();
        let mut h = host();
        let mut breath = BreathState::new(&bundle, h.registry());
        let eye = h.registry().uid_of("ParamEyeLOpen").unwrap();
        h.begin_frame();
        breath.step(1.0);
        breath.apply(&mut h, &HashSet::new(), 1.0, |_| 1.0);
        assert_eq!(h.get(eye), h.base(eye));
    }
}
