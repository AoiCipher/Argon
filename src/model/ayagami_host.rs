//! Argon-owned parameter state backed by the model's Ayagami parameter list.
//!
//! `base` holds the persistent value of every parameter (defaults plus the
//! tracking-inactive preview pose). `scratch` is rebuilt from `base` at the
//! start of each frame and is the only array effects write to. This module is
//! the sole caller of Ayagami's `set_param*`: the rest of the backend mutates
//! `scratch` here and `write_all` pushes it into the renderer driver once.

use std::collections::{HashMap, HashSet};

use ayagami::driver::Driver;
use ayagami::file::ParsedModel;
use ayagami_render::ParamInfo;

/// Immutable, load-time view of the model's parameters.
pub(crate) struct ParamRegistry {
    params: Vec<ParamMeta>,
    /// Dense uid -> position lookup. Ayagami uids are small contiguous integers.
    index_by_uid: Vec<usize>,
    uid_by_id: HashMap<String, u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ParamMeta {
    pub uid: u32,
    pub id: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

impl ParamRegistry {
    fn new(params: Vec<ParamInfo<ParsedModel>>) -> Self {
        let mut max_uid = 0u32;
        let params: Vec<ParamMeta> = params
            .into_iter()
            .map(|info| {
                max_uid = max_uid.max(info.uid);
                ParamMeta {
                    uid: info.uid,
                    id: info.id,
                    min: info.min,
                    max: info.max,
                    default: info.default,
                }
            })
            .collect();
        let mut index_by_uid = vec![usize::MAX; max_uid as usize + 1];
        let mut uid_by_id = HashMap::with_capacity(params.len());
        for (index, meta) in params.iter().enumerate() {
            index_by_uid[meta.uid as usize] = index;
            uid_by_id.insert(meta.id.clone(), meta.uid);
        }
        Self {
            params,
            index_by_uid,
            uid_by_id,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.params.len()
    }

    pub(crate) fn uid_of(&self, id: &str) -> Option<u32> {
        self.uid_by_id.get(id).copied()
    }

    pub(crate) fn get(&self, uid: u32) -> Option<&ParamMeta> {
        self.index_by_uid
            .get(uid as usize)
            .copied()
            .filter(|&index| index != usize::MAX)
            .map(|index| &self.params[index])
    }

    fn index(&self, uid: u32) -> usize {
        self.index_by_uid[uid as usize]
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &ParamMeta> {
        self.params.iter()
    }

    fn defaults(&self) -> Vec<f32> {
        self.params.iter().map(|meta| meta.default).collect()
    }
}

/// The authoritative per-parameter values, indexed by registry position.
pub(crate) struct ParamHost {
    registry: ParamRegistry,
    base: Vec<f32>,
    scratch: Vec<f32>,
}

impl ParamHost {
    pub(crate) fn new(params: Vec<ParamInfo<ParsedModel>>) -> Self {
        let registry = ParamRegistry::new(params);
        let base = registry.defaults();
        let scratch = base.clone();
        Self {
            registry,
            base,
            scratch,
        }
    }

    pub(crate) fn registry(&self) -> &ParamRegistry {
        &self.registry
    }

    /// Start a new frame: discard last frame's scratch effects.
    pub(crate) fn begin_frame(&mut self) {
        self.scratch.copy_from_slice(&self.base);
    }

    /// Set a persistent base value. Used at load for the preview pose.
    #[cfg(test)]
    pub(crate) fn set_base(&mut self, uid: u32, value: f32) {
        let index = self.registry.index(uid);
        self.base[index] = value;
        self.scratch[index] = value;
    }

    pub(crate) fn base(&self, uid: u32) -> f32 {
        self.base[self.registry.index(uid)]
    }

    /// Last value Argon wrote for `uid` this frame.
    pub(crate) fn get(&self, uid: u32) -> f32 {
        self.scratch[self.registry.index(uid)]
    }

    /// Write a temporary, this-frame-only value. Never touches `base`.
    pub(crate) fn set_scratch(&mut self, uid: u32, value: f32) {
        let index = self.registry.index(uid);
        self.scratch[index] = value;
    }

    /// Push every scratch value into the Ayagami driver.
    pub(crate) fn write_all(&self, driver: &mut Driver<ParsedModel>) {
        self.write_except(driver, &HashSet::new());
    }

    /// Push scratch values except parameters owned by another writer (physics
    /// outputs are applied through `Driver::apply_pose` instead).
    pub(crate) fn write_except(&self, driver: &mut Driver<ParsedModel>, skip: &HashSet<u32>) {
        for meta in &self.registry.params {
            if skip.contains(&meta.uid) {
                continue;
            }
            let _ = driver.set_param(meta.uid, self.scratch[self.registry.index(meta.uid)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> Vec<ParamInfo<ParsedModel>> {
        vec![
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
                default: 1.0,
            },
        ]
    }

    #[test]
    fn registry_resolves_ids_and_metadata() {
        let host = ParamHost::new(params());
        assert_eq!(host.registry().len(), 2);
        let uid = host.registry().uid_of("ParamEyeLOpen").expect("known id");
        let meta = host.registry().get(uid).expect("known uid");
        assert_eq!(meta.id, "ParamEyeLOpen");
        assert_eq!(meta.min, 0.0);
        assert_eq!(meta.max, 1.9);
        assert_eq!(meta.default, 1.0);
        assert_eq!(host.registry().uid_of("ParamMissing"), None);
        assert_eq!(host.registry().get(99), None);
    }

    #[test]
    fn base_is_persistent_and_scratch_is_frame_local() {
        let mut host = ParamHost::new(params());
        let angle = host.registry().uid_of("ParamAngleX").unwrap();
        host.set_base(angle, 12.0);
        assert_eq!(host.base(angle), 12.0);
        assert_eq!(host.get(angle), 12.0);

        host.set_scratch(angle, -5.0);
        assert_eq!(host.get(angle), -5.0);
        assert_eq!(host.base(angle), 12.0);

        host.begin_frame();
        assert_eq!(host.get(angle), 12.0);
        assert_eq!(host.base(angle), 12.0);
    }

    #[test]
    fn scratch_effects_do_not_accumulate() {
        let mut host = ParamHost::new(params());
        let eye = host.registry().uid_of("ParamEyeLOpen").unwrap();
        host.set_scratch(eye, host.get(eye) * 0.5);
        assert_eq!(host.get(eye), 0.5);
        host.begin_frame();
        host.set_scratch(eye, host.get(eye) * 0.5);
        assert_eq!(
            host.get(eye),
            0.5,
            "blink multiplies the base, not last frame"
        );
    }
}
