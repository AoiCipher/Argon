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
mod tests;
