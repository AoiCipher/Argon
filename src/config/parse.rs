use crate::gpu::{self, GpuInfo};
use crate::settings::Settings;

use super::plan::{resolve_landmarker, warn_rejected};
use super::types::{CameraSetup, Config, LandmarkerPlan, LandmarkerTarget};

impl Config {
    /// Parse the one settings source: settings.toml.
    pub(crate) fn parse(settings: &Settings) -> (Config, Vec<String>) {
        Self::from_vars(|key| settings.lookup(key))
    }

    pub(super) fn from_vars(get: impl Fn(&str) -> Option<String>) -> (Config, Vec<String>) {
        let mut warnings = Vec::new();
        let defaults = Settings::default();
        let mut config = Config {
            model_path: get("character.model_path").filter(|v| !v.is_empty()),
            character_id: get("character.id").filter(|v| !v.is_empty()),
            landmarker_id: get("character.landmarker_id").filter(|v| !v.is_empty()),
            model: get("model").filter(|v| !v.is_empty()),
            assets_root: get("character.assets_root").filter(|v| !v.is_empty()),
            render_gpu: parse_index(
                "gpu.render",
                "an integer index from --list-gpus",
                &get,
                &mut warnings,
            ),
            landmarker: parse_landmarker(&get, &mut warnings),
            camera: CameraSetup {
                index: parse_u32("camera.index", 0, &get, &mut warnings),
                width: parse_u32("camera.width", defaults.camera.width, &get, &mut warnings),
                height: parse_u32("camera.height", defaults.camera.height, &get, &mut warnings),
                fps: parse_u32("camera.fps", defaults.camera.fps, &get, &mut warnings),
                format: get("camera.format").unwrap_or(defaults.camera.format),
            },
            camera_requested: get("camera.on").is_some_and(|v| v == "true")
                || get("camera_on").is_some_and(|v| v == "true"),
            no_camera: get("camera.no_camera").is_some_and(|v| v == "true"),
            no_infer: get("camera.no_infer").is_some_and(|v| v == "true"),
            profile: get("debug_settings.profile")
                .or_else(|| get("debug.profile"))
                .is_some_and(|v| v == "true"),
            max_texture_size: parse_u32(
                "render.max_texture_size",
                defaults.render.max_texture_size,
                &get,
                &mut warnings,
            ),
        };
        if config.max_texture_size == 0 {
            warnings.push(format!(
                "render.max_texture_size=\"0\" rejected: expected an integer of at least 1; using {} instead",
                defaults.render.max_texture_size
            ));
            config.max_texture_size = defaults.render.max_texture_size;
        }
        (config, warnings)
    }

    pub fn camera_enabled(&self) -> bool {
        self.camera_requested && !self.no_camera
    }

    /// Turn the requested landmarker setting into a plan using real hardware.
    pub fn resolve_landmarker(&self, gpus: &[GpuInfo]) -> (LandmarkerPlan, Vec<String>) {
        resolve_landmarker(&self.landmarker, gpus)
    }

    /// Validate the render index against hardware.
    pub fn resolve_render_gpu(&self, gpus: &[GpuInfo]) -> (Option<usize>, Vec<String>) {
        let Some(index) = self.render_gpu else {
            return (None, Vec::new());
        };
        match gpu::by_index(gpus, index) {
            Ok(_) => (Some(index), Vec::new()),
            Err(reason) => {
                let mut warnings = Vec::new();
                warn_rejected(&mut warnings, &format!("gpu.render={index}"), &reason);
                (None, warnings)
            }
        }
    }
}

fn parse_index(
    key: &str,
    expects: &str,
    get: &impl Fn(&str) -> Option<String>,
    warnings: &mut Vec<String>,
) -> Option<usize> {
    let raw = get(key)?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.parse::<usize>() {
        Ok(value) => Some(value),
        Err(_) => {
            warnings.push(format!(
                "{key}=\"{raw}\" rejected: expected {expects}; using the automatic choice instead"
            ));
            None
        }
    }
}

fn parse_u32(
    key: &str,
    default: u32,
    get: &impl Fn(&str) -> Option<String>,
    warnings: &mut Vec<String>,
) -> u32 {
    let Some(raw) = get(key) else {
        return default;
    };
    match raw.trim().parse::<u32>() {
        Ok(value) => value,
        Err(_) => {
            warnings.push(format!(
                "{key}=\"{raw}\" rejected: expected a non-negative integer; using {default} instead"
            ));
            default
        }
    }
}

pub(crate) fn parse_landmarker(
    get: &impl Fn(&str) -> Option<String>,
    warnings: &mut Vec<String>,
) -> LandmarkerTarget {
    let Some(raw) = get("gpu.landmarker") else {
        return LandmarkerTarget::Auto;
    };
    let value = raw.trim().to_lowercase();
    if value.is_empty() || value == "auto" {
        return LandmarkerTarget::Auto;
    }
    if value == "cpu" {
        return LandmarkerTarget::Cpu;
    }
    let (provider, suffix) = match value.split_once(':') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value.as_str(), None),
    };
    let index = match parse_optional_index(suffix, &value, warnings) {
        Index::None => None,
        Index::Bad => return LandmarkerTarget::Auto,
        Index::Ok(value) => Some(value),
    };
    match provider {
        "cuda" => LandmarkerTarget::Cuda(index),
        "directml" | "dml" => LandmarkerTarget::DirectMl(index),
        _ => LandmarkerTarget::Name(value.clone()),
    }
}

enum Index {
    None,
    Ok(usize),
    Bad,
}

fn parse_optional_index(suffix: Option<&str>, whole: &str, warnings: &mut Vec<String>) -> Index {
    let Some(suffix) = suffix else {
        return Index::None;
    };
    match suffix.parse::<usize>() {
        Ok(value) => Index::Ok(value),
        Err(_) => {
            warnings.push(format!(
                "gpu.landmarker=\"{whole}\" rejected: the part after ':' must be a GPU index number; using automatic detection instead"
            ));
            Index::Bad
        }
    }
}
