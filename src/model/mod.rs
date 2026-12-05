use std::error::Error;
use std::path::{Path, PathBuf};

use crate::cli;

mod ayagami_host;
mod blink;
mod bundle;
mod defaults;
pub(crate) mod effects;
mod pipeline;

pub(crate) use bundle::ModelBundle;
mod physics;
mod scene;
mod texture;
mod tracking;
pub(crate) mod vowel;

pub use scene::ModelScene;
pub(crate) use scene::toggle_expression;
pub(crate) use tracking::{TrackingFrame, TrackingSample};

#[cfg(test)]
pub(crate) use ayagami_host::ParamHost;
#[cfg(test)]
pub(crate) use tracking::TrackingBinding;

/// Print a model's sidecar inventory without touching the GPU. The argument
/// may be a `.model3.json` file or the folder containing one.
pub fn inspect_model(path: &Path) -> Result<(), Box<dyn Error>> {
    cli!("inspect: path={}", path.display());
    let Some(model3) = find_model3(path) else {
        cli!("inspect: model3=none (no .model3.json at this path)");
        cli!(
            "bundle: mappings=0 inputs=0 expressions=0 pose=0 groups=0 hotkeys=0 motions=0 motion_keyed=0 physics_settings=0 physics_outputs=0 warnings=0"
        );
        return Ok(());
    };
    cli!("inspect: model3={}", model3.display());

    let bundle = ModelBundle::load(&model3);
    cli!(
        "bundle: mappings={} inputs={} expressions={} pose={} groups={} hotkeys={} motions={} motion_keyed={} physics_settings={} physics_outputs={} warnings={}",
        bundle.parameters.len(),
        bundle.input_names.len(),
        bundle.expressions.len(),
        usize::from(bundle.pose.is_some()),
        bundle.groups.len(),
        bundle.hotkeys.len(),
        bundle.motions.len(),
        bundle.motion_keyed_params.len(),
        bundle.physics3.setting_count,
        bundle.physics3.output_ids.len(),
        bundle.warnings.len()
    );
    bundle.dump();
    cli!(
        "default-mapping: {}",
        if bundle.parameters.is_empty() {
            format!("active count={}", defaults::mappings().len())
        } else {
            "inactive (character sidecar)".into()
        }
    );
    Ok(())
}

/// Path to a character asset installed beside the source. Returns `None` and
/// prints a skip note when the model is not present, so a clean checkout
/// without the licensed Live2D models still passes its test suite.
#[cfg(test)]
pub(crate) fn character_asset(relative: &str) -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/character")
        .join(relative);
    if path.exists() {
        return Some(path);
    }
    eprintln!("skipping: assets/character/{relative} is not installed");
    None
}

pub(crate) fn find_model3(path: &Path) -> Option<PathBuf> {
    let is_model3 = |p: &Path| {
        p.is_file()
            && p.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".model3.json"))
    };
    if is_model3(path) {
        return Some(path.to_path_buf());
    }
    if !path.is_dir() {
        return None;
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(path)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| is_model3(p))
        .collect();
    found.sort();
    found.into_iter().next()
}

#[cfg(test)]
mod tests;
