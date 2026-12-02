//! Load-time parsing of a model's sidecar files. Everything here produces
//! owned, plain data; no GPU or renderer types are involved, so the same
//! loader backs both the running app and `--inspect-model`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::cli;
use crate::settings::{Keybind, key_id};
use serde_json::Value;
use std::collections::BTreeMap;

/// Maximum number of directory levels below the model folder scanned for
/// motion and expression files. Symlinks are never followed.
const MAX_SCAN_DEPTH: usize = 4;

#[derive(Debug, Clone)]
pub(crate) struct ParamMapping {
    pub input: String,
    pub output: String,
    pub input_low: f32,
    pub input_high: f32,
    pub output_low: f32,
    pub output_high: f32,
    pub use_blinking: bool,
    pub use_breathing: bool,
    pub smoothing: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct ExpressionParam {
    pub id: String,
    pub value: f32,
    pub blend: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ExpressionRef {
    pub name: String,
    pub file: String,
    pub params: Vec<ExpressionParam>,
}

#[derive(Debug, Clone)]
pub(crate) struct ParamGroup {
    pub target: String,
    pub name: String,
    pub ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Hotkey {
    pub action: String,
    pub file: Option<String>,
    pub trigger: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Motion {
    pub path: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct VtubePhysics {
    pub use_physics: bool,
    pub use_legacy: bool,
    pub live2d_fps: f32,
    pub physics_strength: f32,
    pub wind_strength: f32,
    pub dragging_strength: f32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Physics3Info {
    pub setting_count: usize,
    pub input_ids: Vec<String>,
    pub output_ids: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DisplayParam {
    pub id: String,
    pub name: String,
    pub group_id: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DisplayGroup {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DisplayInfo {
    pub parameters: Vec<DisplayParam>,
    pub groups: Vec<DisplayGroup>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ModelBundle {
    pub parameters: Vec<ParamMapping>,
    pub expressions: Vec<ExpressionRef>,
    pub pose: Option<String>,
    pub pose_keyed_params: Vec<String>,
    pub input_names: Vec<String>,
    pub groups: Vec<ParamGroup>,
    pub hotkeys: Vec<Hotkey>,
    pub motions: Vec<Motion>,
    pub motion_keyed_params: Vec<String>,
    pub physics: VtubePhysics,
    pub physics3: Physics3Info,
    pub physics3_path: Option<PathBuf>,
    pub display: DisplayInfo,
    pub has_sidecar: bool,
    pub infer_body: bool,
    pub warnings: Vec<String>,
}

impl ModelBundle {
    /// The mappings actually used for tracking. A character sidecar wins;
    /// models without one get the defaults plus body angles found in their
    /// display metadata and physics inputs.
    /// Default expression keys from the VTS sidecar hotkeys. Blank triggers get
    /// F1…F12 so every expression row has a useful starting key.
    pub(crate) fn expression_keys(&self, model: &str) -> BTreeMap<String, Keybind> {
        self.expressions
            .iter()
            .enumerate()
            .map(|(position, expression)| {
                let trigger = self
                    .hotkeys
                    .iter()
                    .find(|hotkey| hotkey.file.as_deref() == Some(expression.file.as_str()))
                    .and_then(|hotkey| hotkey.trigger.as_deref())
                    .unwrap_or_default();
                (
                    key_id(model, &expression.file),
                    Keybind::from_trigger(trigger, position),
                )
            })
            .collect()
    }

    pub(crate) fn mappings(&self) -> Vec<ParamMapping> {
        if !self.parameters.is_empty() {
            return self.parameters.clone();
        }
        let mut mappings = super::defaults::mappings();
        mappings.extend(self.inferred_body_mappings());
        mappings
    }

    fn inferred_body_mappings(&self) -> Vec<ParamMapping> {
        if !self.infer_body {
            return Vec::new();
        }
        let group_names: HashMap<&str, &str> = self
            .display
            .groups
            .iter()
            .map(|group| (group.id.as_str(), group.name.as_str()))
            .collect();
        let mut ids: Vec<String> = self
            .display
            .parameters
            .iter()
            .filter(|param| {
                param.id.starts_with("ParamBodyAngle")
                    && group_names
                        .get(param.group_id.as_str())
                        .is_some_and(|name| name.to_ascii_lowercase().contains("body"))
            })
            .map(|param| param.id.clone())
            .chain(
                self.physics3
                    .input_ids
                    .iter()
                    .filter(|id| id.starts_with("ParamBodyAngle"))
                    .cloned(),
            )
            .filter(|id| !self.physics3.output_ids.contains(id))
            .collect();
        ids.sort();
        ids.dedup();
        ids.into_iter()
            .filter_map(|id| {
                let (input, low, high) = match id.strip_prefix("ParamBodyAngle")? {
                    "X" => ("FaceAngleX", -30.0, 30.0),
                    "Y" => ("FaceAngleY", -20.0, 20.0),
                    "Z" => ("FaceAngleZ", -30.0, 30.0),
                    _ => return None,
                };
                Some(ParamMapping {
                    input: input.into(),
                    output: id,
                    input_low: low,
                    input_high: high,
                    output_low: -30.0,
                    output_high: 30.0,
                    use_blinking: false,
                    use_breathing: false,
                    smoothing: 0,
                })
            })
            .collect()
    }

    pub(crate) fn load(model3_path: &Path) -> Self {
        let mut bundle = ModelBundle::default();
        let dir = model3_path.parent().unwrap_or_else(|| Path::new("."));
        let Some(model3) = read_json(model3_path, &mut bundle.warnings) else {
            return bundle;
        };

        read_groups(&model3, &mut bundle);
        read_file_references(&model3, &mut bundle);
        let vtube_path = find_vtube(dir, model3_path);
        bundle.has_sidecar = vtube_path.is_some();
        let vtube = vtube_path
            .as_deref()
            .and_then(|path| read_json(path, &mut bundle.warnings));
        if let Some(vtube) = &vtube {
            read_vtube(vtube, &mut bundle);
        }

        if let Some(reference) = model3
            .get("FileReferences")
            .and_then(|value| value.get("Physics"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            let path = dir.join(reference);
            if path.is_file() {
                bundle.physics3_path = Some(path.clone());
                if let Some(physics3) = read_json(&path, &mut bundle.warnings) {
                    read_physics3(&physics3, &mut bundle);
                }
                if !bundle.has_sidecar {
                    bundle.physics.use_physics = true;
                }
            }
        }

        if let Some(reference) = model3
            .get("FileReferences")
            .and_then(|value| value.get("DisplayInfo"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            let path = dir.join(reference);
            if path.is_file()
                && let Some(display) = read_json(&path, &mut bundle.warnings)
            {
                read_display(&display, &mut bundle);
            }
        }

        read_expression_files(dir, &mut bundle);

        let scanned = scan_files(dir, ".motion3.json");
        let mut seen: HashSet<PathBuf> = scanned.iter().cloned().collect();
        for motion in &scanned {
            bundle.motions.push(Motion {
                path: motion.clone(),
            });
        }
        let by_name: HashMap<String, PathBuf> = scanned
            .iter()
            .filter_map(|path| {
                let name = path.file_name()?.to_string_lossy().into_owned();
                Some((name, path.clone()))
            })
            .collect();

        let mut references = Vec::new();
        if let Some(model_motions) = model3.get("Motions").and_then(Value::as_array) {
            for entry in model_motions {
                if let Some(file) = entry.get("File").and_then(Value::as_str) {
                    references.push(file.to_owned());
                }
            }
        }
        if let Some(vtube) = &vtube
            && let Some(files) = vtube.get("FileReferences").and_then(Value::as_object)
        {
            for (key, value) in files {
                if key.contains("Animation")
                    && let Some(file) = value.as_str()
                {
                    references.push(file.to_owned());
                }
            }
        }
        for hotkey in &bundle.hotkeys {
            if let Some(file) = &hotkey.file {
                references.push(file.clone());
            }
        }
        for reference in references {
            add_motion_reference(&reference, dir, &by_name, &mut seen, &mut bundle);
        }

        let mut keyed = HashSet::new();
        for motion in &bundle.motions {
            for id in motion_key_ids(&motion.path) {
                keyed.insert(id);
            }
        }
        bundle.motion_keyed_params = keyed.into_iter().collect();
        bundle.motion_keyed_params.sort();
        if let Some(pose) = bundle.pose.clone() {
            bundle.pose_keyed_params = motion_key_ids(&dir.join(pose));
        }
        bundle
    }

    /// Print the complete sidecar inventory: file references, mappings,
    /// groups, motions and physics. Used by `--inspect-model` and by the
    /// startup dump when debug is enabled.
    pub(crate) fn dump(&self) {
        cli!(
            "driver: sidecar={} infer_body={} display_params={} display_groups={} physics_inputs={} physics_outputs={}",
            self.has_sidecar,
            self.infer_body,
            self.display.parameters.len(),
            self.display.groups.len(),
            self.physics3.input_ids.len(),
            self.physics3.output_ids.len()
        );
        for group in &self.display.groups {
            cli!("display-group: id={} name={}", group.id, group.name);
        }
        for param in &self.display.parameters {
            cli!(
                "display-param: id={} name={} group={}",
                param.id,
                param.name,
                param.group_id
            );
        }
        for id in &self.physics3.input_ids {
            cli!("physics-input: {id}");
        }
        for id in &self.physics3.output_ids {
            cli!("physics-output: {id}");
        }
        for expression in &self.expressions {
            cli!(
                "expression: name={} file={} params={}",
                expression.name,
                expression.file,
                expression.params.len()
            );
            for param in &expression.params {
                cli!(
                    "expression-param: expression={} id={} value={} blend={}",
                    expression.name,
                    param.id,
                    param.value,
                    param.blend
                );
            }
        }
        if let Some(pose) = &self.pose {
            cli!("pose: file={pose} keyed={}", self.pose_keyed_params.len());
            for id in &self.pose_keyed_params {
                cli!("pose-keyed: {id}");
            }
        }
        for name in &self.input_names {
            cli!("input: {name}");
        }
        for mapping in &self.parameters {
            cli!(
                "mapping: input={} output={} in=[{},{}] out=[{},{}] blink={} breath={} smoothing={}",
                mapping.input,
                mapping.output,
                mapping.input_low,
                mapping.input_high,
                mapping.output_low,
                mapping.output_high,
                mapping.use_blinking,
                mapping.use_breathing,
                mapping.smoothing
            );
        }
        for group in &self.groups {
            cli!(
                "group: target={} name={} ids={}",
                group.target,
                group.name,
                group.ids.join(",")
            );
        }
        for hotkey in &self.hotkeys {
            cli!(
                "hotkey: action={} file={}",
                hotkey.action,
                hotkey.file.as_deref().unwrap_or("-")
            );
        }
        for motion in &self.motions {
            cli!("motion: path={}", motion.path.display());
        }
        cli!(
            "physics: use={} legacy={} fps={} strength={} wind={} dragging={}",
            self.physics.use_physics,
            self.physics.use_legacy,
            self.physics.live2d_fps,
            self.physics.physics_strength,
            self.physics.wind_strength,
            self.physics.dragging_strength
        );
        for id in &self.motion_keyed_params {
            cli!("motion-keyed: {id}");
        }
        for warning in &self.warnings {
            cli!("bundle: warning: {warning}");
        }
    }
}

fn read_json(path: &Path, warnings: &mut Vec<String>) -> Option<Value> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            warnings.push(format!("{}: cannot read: {error}", path.display()));
            return None;
        }
    };
    match serde_json::from_str(&text) {
        Ok(value) => Some(value),
        Err(error) => {
            warnings.push(format!("{}: invalid JSON: {error}", path.display()));
            None
        }
    }
}

fn find_vtube(dir: &Path, model3_path: &Path) -> Option<PathBuf> {
    let stem = model3_path
        .file_name()?
        .to_string_lossy()
        .strip_suffix(".model3.json")
        .map(str::to_owned)?;
    let sibling = dir.join(format!("{stem}.vtube.json"));
    if sibling.is_file() {
        return Some(sibling);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".vtube.json"))
        {
            return Some(path);
        }
    }
    None
}

fn read_groups(model3: &Value, bundle: &mut ModelBundle) {
    let Some(groups) = model3.get("Groups").and_then(Value::as_array) else {
        return;
    };
    for group in groups {
        let Some(name) = group.get("Name").and_then(Value::as_str) else {
            continue;
        };
        bundle.groups.push(ParamGroup {
            target: group
                .get("Target")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            name: name.to_owned(),
            ids: group
                .get("Ids")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
        });
    }
}

fn read_file_references(model3: &Value, bundle: &mut ModelBundle) {
    let Some(files) = model3.get("FileReferences") else {
        return;
    };
    if let Some(expressions) = files.get("Expressions").and_then(Value::as_array) {
        for entry in expressions {
            let (name, file) = match entry.as_str() {
                Some(file) => (
                    file.strip_suffix(".exp3.json").unwrap_or(file).to_owned(),
                    file.to_owned(),
                ),
                None => (
                    entry
                        .get("Name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    entry
                        .get("File")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                ),
            };
            bundle.expressions.push(ExpressionRef {
                name,
                file,
                params: Vec::new(),
            });
        }
    }
    bundle.pose = files.get("Pose").and_then(Value::as_str).map(str::to_owned);
}

fn read_expression_files(dir: &Path, bundle: &mut ModelBundle) {
    let mut seen: HashSet<String> = bundle
        .expressions
        .iter()
        .map(|expression| expression.file.clone())
        .collect();
    for path in scan_files(dir, ".exp3.json") {
        let file = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if seen.insert(file.clone()) {
            let name = file.strip_suffix(".exp3.json").unwrap_or(&file).to_owned();
            bundle.expressions.push(ExpressionRef {
                name,
                file,
                params: Vec::new(),
            });
        }
    }
    bundle.expressions.sort_by(|a, b| a.name.cmp(&b.name));
    for expression in &mut bundle.expressions {
        if let Some(value) = read_json(&dir.join(&expression.file), &mut bundle.warnings) {
            expression.params = value
                .get("Parameters")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|param| {
                    Some(ExpressionParam {
                        id: param.get("Id").and_then(Value::as_str)?.to_owned(),
                        value: num(param.get("Value"), 0.0),
                        blend: param
                            .get("Blend")
                            .and_then(Value::as_str)
                            .unwrap_or("Add")
                            .to_owned(),
                    })
                })
                .collect();
        }
    }
}

fn num(value: Option<&Value>, default: f32) -> f32 {
    value
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .unwrap_or(default)
}

fn normalize_input(input: &str) -> Option<String> {
    match input {
        "" | "Brows" => Some(input.to_owned()),
        "EyeLeftX" => Some("EyeRightX".into()),
        "EyeLeftY" => Some("EyeRightY".into()),
        _ => Some(input.to_owned()),
    }
}

fn read_vtube(vtube: &Value, bundle: &mut ModelBundle) {
    if let Some(settings) = vtube.get("ParameterSettings").and_then(Value::as_array) {
        let mut inputs = HashSet::new();
        for setting in settings {
            let raw_input = setting
                .get("Input")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let output = setting
                .get("OutputLive2D")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let use_breathing = setting
                .get("UseBreathing")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let Some(input) = normalize_input(raw_input) else {
                continue;
            };
            if !input.is_empty() {
                inputs.insert(input.clone());
            }
            bundle.parameters.push(ParamMapping {
                input,
                output,
                input_low: num(setting.get("InputRangeLower"), 0.0),
                input_high: num(setting.get("InputRangeUpper"), 1.0),
                output_low: num(setting.get("OutputRangeLower"), 0.0),
                output_high: num(setting.get("OutputRangeUpper"), 1.0),
                use_blinking: setting
                    .get("UseBlinking")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                use_breathing,
                smoothing: num(setting.get("Smoothing"), 0.0) as u32,
            });
        }
        bundle.input_names = inputs.into_iter().collect();
        bundle.input_names.sort();
    }

    if let Some(hotkeys) = vtube.get("Hotkeys").and_then(Value::as_array) {
        for hotkey in hotkeys {
            bundle.hotkeys.push(Hotkey {
                action: hotkey
                    .get("Action")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                file: hotkey
                    .get("File")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                trigger: hotkey
                    .get("Triggers")
                    .and_then(|triggers| triggers.get("Trigger1"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            });
        }
    }

    if let Some(physics) = vtube.get("PhysicsSettings") {
        bundle.physics = VtubePhysics {
            use_physics: physics.get("Use").and_then(Value::as_bool).unwrap_or(false),
            use_legacy: physics
                .get("UseLegacyPhysics")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            live2d_fps: num(physics.get("Live2DPhysicsFPS"), 0.0),
            physics_strength: num(physics.get("PhysicsStrength"), 0.0),
            wind_strength: num(physics.get("WindStrength"), 0.0),
            dragging_strength: num(physics.get("DraggingPhysicsStrength"), 0.0),
        };
    }
}

fn read_display(display: &Value, bundle: &mut ModelBundle) {
    if let Some(parameters) = display.get("Parameters").and_then(Value::as_array) {
        for parameter in parameters {
            let Some(id) = parameter.get("Id").and_then(Value::as_str) else {
                continue;
            };
            bundle.display.parameters.push(DisplayParam {
                id: id.to_owned(),
                name: parameter
                    .get("Name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                group_id: parameter
                    .get("GroupId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            });
        }
    }
    if let Some(groups) = display.get("ParameterGroups").and_then(Value::as_array) {
        for group in groups {
            let Some(id) = group.get("Id").and_then(Value::as_str) else {
                continue;
            };
            bundle.display.groups.push(DisplayGroup {
                id: id.to_owned(),
                name: group
                    .get("Name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            });
        }
    }
}

fn read_physics3(physics3: &Value, bundle: &mut ModelBundle) {
    let Some(settings) = physics3.get("PhysicsSettings").and_then(Value::as_array) else {
        return;
    };
    bundle.physics3.setting_count = settings.len();
    let mut inputs = HashSet::new();
    let mut outputs = HashSet::new();
    for setting in settings {
        for input in setting
            .get("Input")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = input
                .get("Source")
                .and_then(|s| s.get("Id"))
                .and_then(Value::as_str)
            {
                inputs.insert(id.to_owned());
            }
        }
        for output in setting
            .get("Output")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = output
                .get("Destination")
                .and_then(|d| d.get("Id"))
                .and_then(Value::as_str)
            {
                outputs.insert(id.to_owned());
            }
        }
    }
    bundle.physics3.input_ids = inputs.into_iter().collect();
    bundle.physics3.input_ids.sort();
    bundle.physics3.output_ids = outputs.into_iter().collect();
    bundle.physics3.output_ids.sort();
}

fn scan_files(dir: &Path, suffix: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    scan_files_at(dir, suffix, 0, &mut found);
    found.sort();
    found
}

fn scan_files_at(dir: &Path, suffix: &str, depth: usize, found: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            scan_files_at(&path, suffix, depth + 1, found);
        } else if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().ends_with(suffix))
            && let Ok(canonical) = path.canonicalize()
        {
            found.push(canonical);
        }
    }
}

fn add_motion_reference(
    reference: &str,
    dir: &Path,
    by_name: &HashMap<String, PathBuf>,
    seen: &mut HashSet<PathBuf>,
    bundle: &mut ModelBundle,
) {
    if reference.is_empty() {
        return;
    }
    let resolved = dir.join(reference).canonicalize().ok().or_else(|| {
        Path::new(reference)
            .file_name()
            .and_then(|name| by_name.get(&name.to_string_lossy().into_owned()))
            .cloned()
    });
    match resolved {
        Some(path) => {
            if seen.insert(path.clone()) {
                bundle.motions.push(Motion { path });
            }
        }
        None => bundle
            .warnings
            .push(format!("motion reference not found: {reference}")),
    }
}

fn motion_key_ids(path: &Path) -> Vec<String> {
    let Some(value) = read_json(path, &mut Vec::new()) else {
        return Vec::new();
    };
    value
        .get("Curves")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|curve| curve.get("Target").and_then(Value::as_str) == Some("Parameter"))
        .filter_map(|curve| curve.get("Id").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiyori_bundle_has_expected_inventory() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/character/hiyori_vts/hiyori.model3.json");
        let bundle = ModelBundle::load(&path);
        assert_eq!(bundle.parameters.len(), 21);
        assert_eq!(bundle.mappings().len(), 21);
        assert_eq!(bundle.input_names.len(), 12);
        assert_eq!(bundle.hotkeys.len(), 3);
        assert_eq!(bundle.physics3.setting_count, 11);
        assert_eq!(bundle.physics3.output_ids.len(), 35);
        assert_eq!(bundle.motions.len(), 10);
        assert_eq!(bundle.motion_keyed_params.len(), 34);
        assert!(
            bundle
                .motion_keyed_params
                .iter()
                .any(|id| id == "ParamBreath")
        );
        assert!(bundle.groups.iter().any(|group| group.name == "EyeBlink"));
        assert!(bundle.groups.iter().any(|group| group.name == "LipSync"));
        assert!(bundle.physics.use_legacy);
        assert!(bundle.warnings.is_empty(), "{:?}", bundle.warnings);
    }

    #[test]
    fn cheetah_infers_body_angles_and_enables_physics() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/character/cheetah/vtuber cheetah  2.model3.json");
        let mut bundle = ModelBundle::load(&path);
        bundle.infer_body = true;
        assert!(!bundle.has_sidecar);
        assert!(bundle.physics.use_physics);
        assert!(!bundle.display.groups.is_empty());
        let mappings = bundle.mappings();
        for id in ["ParamBodyAngleX", "ParamBodyAngleY", "ParamBodyAngleZ"] {
            assert!(
                mappings.iter().any(|mapping| mapping.output == id),
                "missing inferred mapping for {id}"
            );
        }
        assert!(
            !mappings
                .iter()
                .any(|mapping| mapping.output == "Param11" || mapping.output == "Param12"),
            "physics-owned parameters must stay untouched"
        );
    }

    #[test]
    fn sidecar_mappings_never_gain_inferred_rows() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/character/NaraXZ/NaraXZ.model3.json");
        let bundle = ModelBundle::load(&path);
        assert!(bundle.has_sidecar);
        assert_eq!(bundle.mappings().len(), bundle.parameters.len());
    }

    #[test]
    fn expressions_and_pose_are_read_from_file_references() {
        let dir = std::env::temp_dir().join("argon-bundle-file-references");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("exp.model3.json");
        std::fs::write(
            &path,
            r#"{"Version":3,"FileReferences":{"Moc":"x.moc3","Textures":[],"Pose":"pose.motion3.json","Expressions":[{"Name":"happy","File":"happy.exp3.json"},"sad.exp3.json"]}}"#,
        )
        .expect("write fixture");
        std::fs::write(
            dir.join("happy.exp3.json"),
            r#"{"Parameters":[{"Id":"ParamMouthForm","Value":1.0,"Blend":"Add"}]}"#,
        )
        .expect("write expression");
        std::fs::write(dir.join("sad.exp3.json"), r#"{"Parameters":[]}"#)
            .expect("write expression");
        std::fs::write(dir.join("surprise.exp3.json"), r#"{"Parameters":[]}"#)
            .expect("write loose expression");
        std::fs::write(
            dir.join("pose.motion3.json"),
            r#"{"Curves":[{"Target":"Parameter","Id":"ParamBodyAngleZ"}]}"#,
        )
        .expect("write pose");

        let bundle = ModelBundle::load(&path);
        assert_eq!(bundle.expressions.len(), 3);
        assert_eq!(bundle.expressions[0].name, "happy");
        assert_eq!(bundle.expressions[0].file, "happy.exp3.json");
        assert_eq!(bundle.expressions[0].params.len(), 1);
        assert_eq!(bundle.expressions[0].params[0].id, "ParamMouthForm");
        assert_eq!(bundle.expressions[0].params[0].blend, "Add");
        assert_eq!(bundle.expressions[1].name, "sad");
        assert_eq!(bundle.expressions[2].name, "surprise");
        assert_eq!(bundle.pose.as_deref(), Some("pose.motion3.json"));
        assert_eq!(bundle.pose_keyed_params, ["ParamBodyAngleZ"]);
        assert!(bundle.warnings.is_empty(), "{:?}", bundle.warnings);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_sidecars_are_empty_not_fatal() {
        let dir = std::env::temp_dir().join("argon-bundle-missing-sidecars");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("empty.model3.json");
        std::fs::write(
            &path,
            r#"{"Version":3,"FileReferences":{"Moc":"x.moc3","Textures":[]}}"#,
        )
        .expect("write fixture");
        let bundle = ModelBundle::load(&path);
        assert!(bundle.parameters.is_empty());
        assert_eq!(bundle.mappings().len(), 12);
        assert!(bundle.motions.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sidecar_aliases_and_empty_input_are_kept() {
        assert_eq!(normalize_input("Brows").as_deref(), Some("Brows"));
        assert_eq!(normalize_input("EyeLeftX").as_deref(), Some("EyeRightX"));
        assert_eq!(normalize_input("EyeLeftY").as_deref(), Some("EyeRightY"));
        assert_eq!(normalize_input("").as_deref(), Some(""));

        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/character/NaraXZ/NaraXZ.model3.json");
        let bundle = ModelBundle::load(&path);
        assert!(
            bundle
                .parameters
                .iter()
                .any(|mapping| mapping.input == "Brows")
        );
        assert!(
            bundle
                .parameters
                .iter()
                .any(|mapping| mapping.input.is_empty() && mapping.use_breathing)
        );
        assert!(bundle.input_names.iter().any(|name| name == "Brows"));
        assert!(!bundle.input_names.iter().any(|name| name.is_empty()));
    }
}
