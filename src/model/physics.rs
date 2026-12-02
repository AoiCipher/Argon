//! Bridge between Argon's scratch values and Ayagami's physics engine.
//!
//! One `Pose` is filled from scratch each frame, advanced by the engine, applied
//! through `Driver::apply_pose`, and its outputs copied back into scratch so
//! `ParamHost::get` stays authoritative. Physics runs last so every other
//! effect's final value is what feeds the simulation. VTube's strength, wind
//! and dragging multipliers are recorded in the bundle but deliberately not
//! applied: they are not part of this milestone.

use std::collections::HashSet;

use ayagami::driver::Driver;
use ayagami::file::ParsedModel;
use ayagami::meta::Physics3;
use ayagami::physics::{PhysicsEngine, PhysicsOptions};
use ayagami::pose::{Key, Pose};

use super::ayagami_host::{ParamHost, ParamRegistry};
use super::bundle::ModelBundle;

pub(crate) struct PhysicsBridge {
    engine: PhysicsEngine,
    pose: Pose,
    /// Every registry parameter, resolved once at load. The pose is rebuilt
    /// from scratch through this list so `apply_pose` writes the final state.
    all_keys: Vec<(Key<'static>, u32)>,
    /// Physics-owned ids, cross-checked against the engine key sets.
    output_keys: Vec<(Key<'static>, u32)>,
    output_uids: HashSet<u32>,
    input_key_count: usize,
    rotation_boost: f32,
    warnings: Vec<String>,
}

impl PhysicsBridge {
    pub(crate) fn new(
        model: &ParsedModel,
        registry: &ParamRegistry,
        bundle: &ModelBundle,
        host: &ParamHost,
    ) -> Option<Self> {
        if !bundle.physics.use_physics {
            return None;
        }
        let path = bundle.physics3_path.as_ref()?;
        let config: Physics3 = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;

        // UseLegacyPhysics is true for the reference model, and the docs call
        // 0.2 the compatibility rotation boost, so this is the official
        // compatibility preset rather than the "improved" ones.
        let options = PhysicsOptions::compatible(None);
        let rotation_boost = options.rotation_boost;
        let mut engine = PhysicsEngine::new(config, options);

        let mut warnings = Vec::new();
        let input_keys = collect_keys(
            &bundle.physics3.input_ids,
            engine.input_key_set(),
            registry,
            "input",
            &mut warnings,
        );
        let output_keys = collect_keys(
            &bundle.physics3.output_ids,
            engine.output_key_set(),
            registry,
            "output",
            &mut warnings,
        );
        let output_uids = output_keys.iter().map(|(_, uid)| *uid).collect();
        let input_key_count = input_keys.len();

        let mut pose = Pose::new(model);
        for (key, uid) in &input_keys {
            pose.set(key, host.base(*uid));
        }
        engine.settle(&pose);

        let all_keys = registry
            .iter()
            .map(|meta| (Key::from_param(meta.id.clone()), meta.uid))
            .collect();

        Some(Self {
            engine,
            pose,
            all_keys,
            output_keys,
            output_uids,
            input_key_count,
            rotation_boost,
            warnings,
        })
    }

    pub(crate) fn rotation_boost(&self) -> f32 {
        self.rotation_boost
    }

    pub(crate) fn options_label() -> &'static str {
        "compatible(None)"
    }

    pub(crate) fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Parameters the engine writes; `ParamHost` skips these when pushing
    /// scratch to the driver, since `apply_pose` owns them.
    pub(crate) fn output_uids(&self) -> &HashSet<u32> {
        &self.output_uids
    }

    pub(crate) fn input_key_count(&self) -> usize {
        self.input_key_count
    }

    pub(crate) fn output_key_count(&self) -> usize {
        self.output_keys.len()
    }

    pub(crate) fn apply(
        &mut self,
        host: &mut ParamHost,
        driver: &mut Driver<ParsedModel>,
        dt: f32,
    ) {
        for (key, uid) in &self.all_keys {
            self.pose.set(key, host.get(*uid));
        }
        self.engine.update(&mut self.pose, dt);
        for (key, uid) in &self.output_keys {
            if let Some(value) = self.pose.get_flattened(key) {
                host.set_scratch(*uid, value);
            }
        }
        driver.apply_pose(&self.pose);
    }
}

fn collect_keys(
    ids: &[String],
    engine_keys: &HashSet<Key<'static>>,
    registry: &ParamRegistry,
    label: &str,
    warnings: &mut Vec<String>,
) -> Vec<(Key<'static>, u32)> {
    let mut resolved = Vec::new();
    let mut seen = HashSet::new();
    for id in ids {
        let key = Key::from_param(id.clone());
        if !engine_keys.contains(&key) {
            warnings.push(format!(
                "physics {label} id '{id}' missing from engine key set"
            ));
            continue;
        }
        let Some(uid) = registry.uid_of(id) else {
            warnings.push(format!(
                "physics {label} id '{id}' is not a model parameter"
            ));
            continue;
        };
        if seen.insert(uid) {
            resolved.push((key, uid));
        }
    }
    for key in engine_keys {
        match key {
            Key::Param(id) => {
                if !ids.iter().any(|parsed| parsed == id.as_ref()) {
                    warnings.push(format!(
                        "physics {label} engine key '{id}' absent from parsed ids"
                    ));
                }
            }
            Key::Part(id) => {
                warnings.push(format!("physics {label} part key '{id}' is unsupported"))
            }
        }
    }
    resolved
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

    fn hiyori_model() -> ParsedModel {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/character/hiyori_vts/hiyori.moc3");
        let mut file = std::fs::File::open(path).expect("moc3 exists");
        ParsedModel::load(&mut file).expect("valid moc3")
    }

    fn host_for(bundle: &ModelBundle) -> ParamHost {
        let mut ids = bundle.physics3.input_ids.clone();
        ids.extend(bundle.physics3.output_ids.iter().cloned());
        ids.push("ParamAngleX".into());
        ids.push("ParamEyeLOpen".into());
        ids.push("ParamBreath".into());
        ids.sort();
        ids.dedup();
        let params = ids
            .into_iter()
            .enumerate()
            .map(|(uid, id)| ParamInfo {
                uid: uid as u32,
                id,
                min: -100.0,
                max: 100.0,
                default: 0.0,
            })
            .collect();
        ParamHost::new(params)
    }

    #[test]
    fn cross_check_resolves_all_physics_ids() {
        let bundle = hiyori_bundle();
        let model = hiyori_model();
        let host = host_for(&bundle);
        let bridge =
            PhysicsBridge::new(&model, host.registry(), &bundle, &host).expect("physics enabled");
        assert!(bridge.warnings().is_empty(), "{:?}", bridge.warnings());
        assert_eq!(bridge.input_key_count(), 5);
        assert_eq!(bridge.output_key_count(), 35);
        assert_eq!(bridge.rotation_boost(), 0.2);
    }

    #[test]
    fn apply_keeps_scratch_finite_and_never_writes_base() {
        let bundle = hiyori_bundle();
        let model = hiyori_model();
        let mut host = host_for(&bundle);
        let mut bridge =
            PhysicsBridge::new(&model, host.registry(), &bundle, &host).expect("physics enabled");
        let mut driver = Driver::new(&model);

        let angle = host.registry().uid_of("ParamAngleX").unwrap();
        host.set_base(angle, 12.0);
        host.begin_frame();
        host.set_scratch(angle, 30.0);
        bridge.apply(&mut host, &mut driver, 0.1);

        assert_eq!(host.base(angle), 12.0, "base is untouched");
        for meta in host.registry().iter() {
            assert!(
                host.get(meta.uid).is_finite(),
                "{} became non-finite",
                meta.id
            );
            assert_eq!(
                host.base(meta.uid),
                if meta.uid == angle { 12.0 } else { 0.0 }
            );
        }
        assert!(
            bridge
                .output_uids()
                .contains(&host.registry().uid_of("ParamHairFront").unwrap())
        );
    }
}
