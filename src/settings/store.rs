use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::file::{
    KeybindFile, SessionFile, load_keybinds, load_session, patch_text, save_keybinds, save_session,
    sibling, write_atomic,
};
use super::keybinds::KeybindStore;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct LastCamera {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct BackgroundSettings {
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ViewSettings {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub window_width: u32,
    pub window_height: u32,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            window_width: 800,
            window_height: 800,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct CharacterSettings {
    pub model_path: String,
    pub assets_root: String,
}

impl Default for CharacterSettings {
    fn default() -> Self {
        Self {
            model_path: String::new(),
            assets_root: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct CameraSettings {
    pub index: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub format: String,
    pub on: bool,
    pub preview_width: u32,
    pub preview_height: u32,
    pub preview_x: Option<i32>,
    pub preview_y: Option<i32>,
    pub no_camera: bool,
    pub no_infer: bool,
}

impl Default for CameraSettings {
    fn default() -> Self {
        Self {
            index: 0,
            width: 640,
            height: 480,
            fps: 30,
            format: "YUYV".into(),
            on: false,
            preview_width: 480,
            preview_height: 270,
            preview_x: None,
            preview_y: None,
            no_camera: false,
            no_infer: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct GpuSettings {
    pub render: Option<usize>,
    pub landmarker: String,
    pub max_texture_dim: u32,
}

impl Default for GpuSettings {
    fn default() -> Self {
        Self {
            render: None,
            landmarker: "auto".into(),
            max_texture_dim: 8192,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct RendererSettings {
    pub show_fps: bool,
    pub low_fps_threshold: u32,
    pub low_fps_warning: bool,
}

impl Default for RendererSettings {
    fn default() -> Self {
        Self {
            show_fps: false,
            low_fps_threshold: 24,
            low_fps_warning: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct RenderSettings {
    pub max_render_height: u32,
    pub resize_debounce_ms: u64,
    pub anisotropy: u32,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            max_render_height: 2160,
            resize_debounce_ms: 150,
            anisotropy: 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct EffectSettings {
    pub auto_blink: String,
    pub blink_duration_ms: u32,
    pub blink_interval_min_ms: u32,
    pub blink_interval_max_ms: u32,
}

impl Default for EffectSettings {
    fn default() -> Self {
        Self {
            auto_blink: "auto".into(),
            blink_duration_ms: 160,
            blink_interval_min_ms: 2000,
            blink_interval_max_ms: 6000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct TrackingSettings {
    pub min_detection_confidence: f32,
    pub face_presence_acquire: f32,
    pub face_presence_lose: f32,
    pub lose_grace_ms: u64,
    pub min_face_area: f32,
    pub max_face_area: f32,
    pub min_eye_face_ratio: f32,
    pub max_eye_face_ratio: f32,
    pub max_head_deg_per_s: f32,
    pub max_channel_jump: f32,
    pub dropout_hold_ms: u64,
    pub stale_ms: u64,
    pub ramp_in_ms: u64,
    pub ramp_out_ms: u64,
    pub roi_smoothing: bool,
    pub roi_move_threshold: f32,
    pub eye_close_raw: f32,
    pub infer_body: bool,
    pub filter: FilterSettings,
}

impl Default for TrackingSettings {
    fn default() -> Self {
        Self {
            min_detection_confidence: 0.5,
            face_presence_acquire: 0.6,
            face_presence_lose: 0.4,
            lose_grace_ms: 150,
            min_face_area: 0.01,
            max_face_area: 0.9,
            min_eye_face_ratio: 0.35,
            max_eye_face_ratio: 0.85,
            max_head_deg_per_s: 900.0,
            max_channel_jump: 0.6,
            dropout_hold_ms: 250,
            stale_ms: 500,
            ramp_in_ms: 0,
            ramp_out_ms: 500,
            roi_smoothing: true,
            roi_move_threshold: 0.03,
            eye_close_raw: 0.10,
            infer_body: true,
            filter: FilterSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct FilterSettings {
    pub preset: String,
    pub head_min_cutoff: Option<f32>,
    pub head_beta: Option<f32>,
    pub gaze_min_cutoff: Option<f32>,
    pub gaze_beta: Option<f32>,
    pub mouth_min_cutoff: Option<f32>,
    pub mouth_beta: Option<f32>,
    pub eyes_min_cutoff: Option<f32>,
    pub eyes_beta: Option<f32>,
    pub brows_min_cutoff: Option<f32>,
    pub brows_beta: Option<f32>,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            preset: "low".into(),
            head_min_cutoff: None,
            head_beta: None,
            gaze_min_cutoff: None,
            gaze_beta: None,
            mouth_min_cutoff: None,
            mouth_beta: None,
            eyes_min_cutoff: None,
            eyes_beta: None,
            brows_min_cutoff: None,
            brows_beta: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PerformanceSettings {
    pub tracking_fps: u32,
    pub render_fps: u32,
    pub idle_render_fps: u32,
    pub preview_fps: u32,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {
            tracking_fps: 10,
            render_fps: 30,
            idle_render_fps: 30,
            preview_fps: 30,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct DebugSettings {
    pub profile: bool,
    pub tracking_metrics: bool,
    pub tracking_probe: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub version: u32,
    pub debug: bool,
    /// Selected face model, relative to `assets/model`.
    pub model: String,
    pub character: CharacterSettings,
    pub background: BackgroundSettings,
    pub view: ViewSettings,
    pub camera: CameraSettings,
    pub gpu: GpuSettings,
    pub renderer: RendererSettings,
    pub render: RenderSettings,
    pub effects: EffectSettings,
    pub tracking: TrackingSettings,
    pub performance: PerformanceSettings,
    pub debug_settings: DebugSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            debug: false,
            model: String::new(),
            character: CharacterSettings::default(),
            background: BackgroundSettings::default(),
            view: ViewSettings::default(),
            camera: CameraSettings::default(),
            gpu: GpuSettings::default(),
            renderer: RendererSettings::default(),
            render: RenderSettings::default(),
            effects: EffectSettings::default(),
            tracking: TrackingSettings::default(),
            performance: PerformanceSettings::default(),
            debug_settings: DebugSettings::default(),
        }
    }
}

impl Settings {
    /// Flat view used by the config parser. Only canonical keys are exposed.
    pub(crate) fn lookup(&self, key: &str) -> Option<String> {
        let value = match key {
            "version" => self.version.to_string(),
            "debug" => self.debug.to_string(),
            "model" => self.model.clone(),
            "character.model_path" => self.character.model_path.clone(),
            "character.assets_root" => self.character.assets_root.clone(),
            "background.path" => self.background.path.clone(),
            "view.zoom" => self.view.zoom.to_string(),
            "view.pan_x" => self.view.pan_x.to_string(),
            "view.pan_y" => self.view.pan_y.to_string(),
            "view.window_width" => self.view.window_width.to_string(),
            "view.window_height" => self.view.window_height.to_string(),
            "camera.index" => self.camera.index.to_string(),
            "camera.width" => self.camera.width.to_string(),
            "camera.height" => self.camera.height.to_string(),
            "camera.fps" => self.camera.fps.to_string(),
            "camera.format" => self.camera.format.clone(),
            "camera.on" => self.camera.on.to_string(),
            "camera.preview_width" => self.camera.preview_width.to_string(),
            "camera.preview_height" => self.camera.preview_height.to_string(),
            "camera.preview_x" => self.camera.preview_x?.to_string(),
            "camera.preview_y" => self.camera.preview_y?.to_string(),
            "camera.no_camera" => self.camera.no_camera.to_string(),
            "camera.no_infer" => self.camera.no_infer.to_string(),
            "gpu.render" => self.gpu.render?.to_string(),
            "gpu.landmarker" => self.gpu.landmarker.clone(),
            "gpu.max_texture_dim" => self.gpu.max_texture_dim.to_string(),
            "renderer.show_fps" => self.renderer.show_fps.to_string(),
            "renderer.low_fps_threshold" => self.renderer.low_fps_threshold.to_string(),
            "renderer.low_fps_warning" => self.renderer.low_fps_warning.to_string(),
            "render.max_render_height" => self.render.max_render_height.to_string(),
            "render.resize_debounce_ms" => self.render.resize_debounce_ms.to_string(),
            "render.anisotropy" => self.render.anisotropy.to_string(),
            "effects.auto_blink" => self.effects.auto_blink.clone(),
            "effects.blink_duration_ms" => self.effects.blink_duration_ms.to_string(),
            "effects.blink_interval_min_ms" => self.effects.blink_interval_min_ms.to_string(),
            "effects.blink_interval_max_ms" => self.effects.blink_interval_max_ms.to_string(),
            "tracking.min_detection_confidence" => {
                self.tracking.min_detection_confidence.to_string()
            }
            "tracking.face_presence_acquire" => self.tracking.face_presence_acquire.to_string(),
            "tracking.face_presence_lose" => self.tracking.face_presence_lose.to_string(),
            "tracking.lose_grace_ms" => self.tracking.lose_grace_ms.to_string(),
            "tracking.min_face_area" => self.tracking.min_face_area.to_string(),
            "tracking.max_face_area" => self.tracking.max_face_area.to_string(),
            "tracking.min_eye_face_ratio" => self.tracking.min_eye_face_ratio.to_string(),
            "tracking.max_eye_face_ratio" => self.tracking.max_eye_face_ratio.to_string(),
            "tracking.max_head_deg_per_s" => self.tracking.max_head_deg_per_s.to_string(),
            "tracking.max_channel_jump" => self.tracking.max_channel_jump.to_string(),
            "tracking.dropout_hold_ms" => self.tracking.dropout_hold_ms.to_string(),
            "tracking.stale_ms" => self.tracking.stale_ms.to_string(),
            "tracking.ramp_in_ms" => self.tracking.ramp_in_ms.to_string(),
            "tracking.ramp_out_ms" => self.tracking.ramp_out_ms.to_string(),
            "tracking.roi_smoothing" => self.tracking.roi_smoothing.to_string(),
            "tracking.roi_move_threshold" => self.tracking.roi_move_threshold.to_string(),
            "tracking.eye_close_raw" => self.tracking.eye_close_raw.to_string(),
            "tracking.infer_body" => self.tracking.infer_body.to_string(),
            "tracking.filter.preset" => self.tracking.filter.preset.clone(),
            "tracking.filter.head_min_cutoff" => self.tracking.filter.head_min_cutoff?.to_string(),
            "tracking.filter.head_beta" => self.tracking.filter.head_beta?.to_string(),
            "tracking.filter.gaze_min_cutoff" => self.tracking.filter.gaze_min_cutoff?.to_string(),
            "tracking.filter.gaze_beta" => self.tracking.filter.gaze_beta?.to_string(),
            "tracking.filter.mouth_min_cutoff" => {
                self.tracking.filter.mouth_min_cutoff?.to_string()
            }
            "tracking.filter.mouth_beta" => self.tracking.filter.mouth_beta?.to_string(),
            "tracking.filter.eyes_min_cutoff" => self.tracking.filter.eyes_min_cutoff?.to_string(),
            "tracking.filter.eyes_beta" => self.tracking.filter.eyes_beta?.to_string(),
            "tracking.filter.brows_min_cutoff" => {
                self.tracking.filter.brows_min_cutoff?.to_string()
            }
            "tracking.filter.brows_beta" => self.tracking.filter.brows_beta?.to_string(),
            "performance.tracking_fps" => self.performance.tracking_fps.to_string(),
            "performance.render_fps" => self.performance.render_fps.to_string(),
            "performance.idle_render_fps" => self.performance.idle_render_fps.to_string(),
            "performance.preview_fps" => self.performance.preview_fps.to_string(),
            "debug.profile" | "debug_settings.profile" => self.debug_settings.profile.to_string(),
            "debug.tracking_metrics" | "debug_settings.tracking_metrics" => {
                self.debug_settings.tracking_metrics.to_string()
            }
            "debug.tracking_probe" | "debug_settings.tracking_probe" => {
                self.debug_settings.tracking_probe.to_string()
            }
            _ => return None,
        };
        Some(value)
    }
}

#[allow(dead_code)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Selection<C, S> {
    Configured(C),
    Saved(S),
    Default(S),
}

#[allow(dead_code)]
pub(crate) fn select<C, S>(configured: Option<C>, saved: Option<S>, default: S) -> Selection<C, S> {
    match (configured, saved) {
        (Some(value), _) => Selection::Configured(value),
        (None, Some(value)) => Selection::Saved(value),
        (None, None) => Selection::Default(default),
    }
}

// Where settings.toml lives. Windows keeps it beside the executable (portable
// install); macOS uses Application Support; Linux uses the XDG config dir.
pub(crate) fn settings_path() -> Option<PathBuf> {
    let home = home_dir();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    settings_path_with_env(std::env::consts::OS, home, exe_dir, xdg)
}

#[cfg(test)]
pub(crate) fn settings_path_for(os: &str) -> Option<PathBuf> {
    settings_path_for_env(os, None)
}

#[cfg(test)]
pub(crate) fn settings_path_for_env(os: &str, xdg_override: Option<PathBuf>) -> Option<PathBuf> {
    let home = home_dir();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let xdg = xdg_override.or_else(|| {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    });
    settings_path_with_env(os, home, exe_dir, xdg)
}

#[cfg(test)]
pub(crate) fn settings_path_with(
    os: &str,
    home: Option<PathBuf>,
    exe_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    settings_path_with_env(os, home, exe_dir, xdg)
}

pub(crate) fn settings_path_with_env(
    os: &str,
    home: Option<PathBuf>,
    exe_dir: Option<PathBuf>,
    xdg: Option<PathBuf>,
) -> Option<PathBuf> {
    match os {
        "windows" => exe_dir.map(|dir| dir.join("settings.toml")),
        "macos" => home.map(|dir| {
            dir.join("Library")
                .join("Application Support")
                .join("Argon")
                .join("settings.toml")
        }),
        "linux" => {
            let base = xdg.or_else(|| home.map(|dir| dir.join(".config")));
            base.map(|dir| dir.join("argon").join("settings.toml"))
        }
        _ => exe_dir.map(|dir| dir.join("settings.toml")),
    }
}

// Aliases for callers/tests that use other names.
#[cfg(test)]
pub(crate) fn settings_path_on(os: &str) -> Option<PathBuf> {
    settings_path_for(os)
}
#[cfg(test)]
pub(crate) fn settings_dir(os: &str) -> Option<PathBuf> {
    settings_path_for(os)
}
#[cfg(test)]
pub(crate) fn settings_dir_for(os: &str) -> Option<PathBuf> {
    settings_path_for(os)
}
#[cfg(test)]
pub(crate) fn config_path_for(os: &str) -> Option<PathBuf> {
    settings_path_for(os)
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

// Migration helper: copy an old settings file into the new location once.
pub(crate) fn migrate_settings_if_needed(old: &Path, new: &Path) -> std::io::Result<bool> {
    if new.exists() {
        return Ok(false);
    }
    if !old.exists() {
        return Ok(false);
    }
    if let Some(parent) = new.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(old, new)?;
    crate::diag!("settings: migrated {} to {}", old.display(), new.display());
    Ok(true)
}

#[cfg(test)]
pub(crate) fn migrate_settings(old: &Path, new: &Path) -> std::io::Result<bool> {
    migrate_settings_if_needed(old, new)
}
#[cfg(test)]
pub(crate) fn migrate_if_needed(old: &Path, new: &Path) -> std::io::Result<bool> {
    migrate_settings_if_needed(old, new)
}
#[cfg(test)]
pub(crate) fn migrate_settings_file(old: &Path, new: &Path) -> std::io::Result<bool> {
    migrate_settings_if_needed(old, new)
}
#[cfg(test)]
pub(crate) fn copy_if_missing(old: &Path, new: &Path) -> std::io::Result<bool> {
    migrate_settings_if_needed(old, new)
}
#[cfg(test)]
pub(crate) fn migrate_once(old: &Path, new: &Path) -> std::io::Result<bool> {
    migrate_settings_if_needed(old, new)
}

#[cfg(test)]
pub(crate) fn legacy_settings_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("settings.toml")))
}

pub(crate) fn load_at_startup() -> Settings {
    // One-time migration from the legacy location beside the executable (or
    // inside a macOS bundle) to the new per-OS location. Keep the original.
    if let Some(new_path) = settings_path() {
        let old_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        if let Some(old_dir) = old_dir {
            let old_settings = old_dir.join("settings.toml");
            if old_settings != new_path {
                match migrate_settings_if_needed(&old_settings, &new_path) {
                    Ok(true) => {}
                    Ok(false) => {}
                    Err(error) => crate::diag!(
                        "settings: migration from {} failed: {error}",
                        old_settings.display()
                    ),
                }
                for name in ["state.toml", "keybinds.toml"] {
                    let old_side = old_dir.join(name);
                    let new_side = new_path
                        .parent()
                        .map(|dir| dir.join(name))
                        .unwrap_or_else(|| PathBuf::from(name));
                    if let Err(error) = migrate_settings_if_needed(&old_side, &new_side) {
                        crate::diag!("settings: migration of {name} failed: {error}");
                    }
                }
            }
        }
    }
    let Some(path) = settings_path() else {
        crate::diag!("settings: cannot locate the settings directory; using defaults");
        return Settings::default();
    };
    let (settings, warnings) = load_or_create(&path);
    for warning in warnings {
        crate::diag!("settings: {warning}");
    }
    settings
}

pub(super) fn load_or_create(path: &Path) -> (Settings, Vec<String>) {
    let mut warnings = Vec::new();
    let (settings, found, load_warnings) = load(path);
    warnings.extend(load_warnings);
    let state_path = sibling(path, "state.toml");
    migrate_session(path, &state_path, &mut warnings);
    if !state_path.exists() && save_session(&state_path, &SessionFile::default()).is_err() {
        warnings.push("cannot create state.toml; using no saved choices".into());
    }
    let keybinds_path = sibling(path, "keybinds.toml");
    if !keybinds_path.exists() && save_keybinds(&keybinds_path, &KeybindFile::default()).is_err() {
        warnings.push("cannot create keybinds.toml; using no overrides".into());
    }
    if !found || missing_new_keys(path) {
        save(&settings, path);
    }
    (settings, warnings)
}

/// Move legacy session values into state.toml once, without disturbing a
/// state file the user has already edited. Legacy keys stay in settings.toml
/// until the next format-preserving write removes them.
fn migrate_session(path: &Path, state_path: &Path, warnings: &mut Vec<String>) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let Ok(table) = toml::from_str::<toml::Table>(&text) else {
        return;
    };
    let mut session = load_session(state_path);
    if session.last_character.is_none() {
        session.last_character = folder(&table, "last_character", warnings).or_else(|| {
            table
                .get("character")
                .and_then(toml::Value::as_table)
                .and_then(|character| folder(character, "id", warnings))
        });
    }
    if session.last_landmarker.is_none() {
        session.last_landmarker = folder(&table, "last_landmarker", warnings).or_else(|| {
            table
                .get("character")
                .and_then(toml::Value::as_table)
                .and_then(|character| folder(character, "landmarker_id", warnings))
        });
    }
    if session.last_camera == LastCamera::default()
        && let Some(camera) = table.get("last_camera").and_then(toml::Value::as_table)
    {
        session.last_camera = LastCamera {
            index: field(camera, "", "index", warnings),
            name: field(camera, "", "name", warnings),
        };
    }
    if session != load_session(state_path) && save_session(state_path, &session).is_err() {
        warnings.push("cannot save state.toml; session choices will not persist".into());
    }
}

fn missing_new_keys(path: &Path) -> bool {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            !text.contains("eye_close_raw")
                || !text.contains("infer_body")
                || !text.contains("preview_width")
                || !text.contains("preview_height")
                || !text.contains("window_width")
                || !text.contains("blink_duration_ms")
                || !text.contains("max_render_height")
                || text.contains("# Setting for ")
                || text.contains("last_character")
                || text.contains("camera_on")
                || text.contains("onnx_provider")
                || text.contains("hide_logo")
                || text.contains("auto_breath")
                || !text.contains("model =")
        }
        Err(_) => true,
    }
}

/// Replace settings.toml with defaults, including side files. Each staged write
/// leaves the old file intact on failure.
pub(crate) fn factory_reset(path: &Path) -> io::Result<()> {
    write_file(&Settings::default(), path, true)?;
    save_session(&sibling(path, "state.toml"), &SessionFile::default())?;
    save_keybinds(&sibling(path, "keybinds.toml"), &KeybindFile::default())
}

/// The loaded settings plus where to persist them. The window manager holds one
/// so UI actions can record the user's choices without rewriting hand edits.
pub(crate) struct SettingsStore {
    pub settings: Settings,
    pub session: SessionFile,
    pub keybinds: KeybindStore,
    path: Option<PathBuf>,
}

impl SettingsStore {
    pub fn from_settings(settings: Settings) -> Self {
        let path = settings_path();
        let (session, keybinds) = match &path {
            Some(path) => {
                let session = load_session(&sibling(path, "state.toml"));
                let keybinds = load_keybinds(&sibling(path, "keybinds.toml"));
                (
                    session,
                    KeybindStore::load(keybinds.expressions, keybinds.clear_all),
                )
            }
            None => (SessionFile::default(), KeybindStore::default()),
        };
        Self {
            settings,
            session,
            keybinds,
            path,
        }
    }

    /// Persist settings, session, and expression overrides. A failed save logs
    /// a warning and never crashes; in-memory values stay intact.
    pub fn persist(&self) {
        let Some(path) = &self.path else {
            return;
        };
        save(&self.settings, path);
        if let Err(error) = save_session(&sibling(path, "state.toml"), &self.session) {
            crate::diag!("settings: cannot save state.toml: {error}");
        }
        let file = KeybindFile {
            expressions: self.keybinds.overrides().clone(),
            clear_all: Some(self.keybinds.clear_all().display()),
        };
        if let Err(error) = save_keybinds(&sibling(path, "keybinds.toml"), &file) {
            crate::diag!("settings: cannot save keybinds.toml: {error}");
        }
    }

    /// Record the resolved asset ids and drop stale ones. Only writes when a
    /// value actually changes.
    pub fn apply_asset_selection(
        &mut self,
        character: Option<&str>,
        landmarker: Option<&str>,
        clear_character: bool,
        clear_landmarker: bool,
    ) {
        let mut changed = false;
        if clear_character && self.session.last_character.take().is_some() {
            changed = true;
        }
        if clear_landmarker && self.session.last_landmarker.take().is_some() {
            changed = true;
        }
        if let Some(id) = character
            && self.session.last_character.as_deref() != Some(id)
        {
            self.session.last_character = Some(id.to_string());
            changed = true;
        }
        if let Some(id) = landmarker
            && self.session.last_landmarker.as_deref() != Some(id)
        {
            self.session.last_landmarker = Some(id.to_string());
            changed = true;
        }
        if changed {
            self.persist();
        }
    }

    /// Remember the camera the user actually started, including its name so a
    /// later launch can match it by identity instead of a fragile index.
    pub fn set_last_camera(&mut self, camera: LastCamera, on: bool) {
        self.session.last_camera = camera;
        self.settings.camera.on = on;
        self.persist();
    }
}

const LEGACY_KEYS: &[&str] = &[
    "hide_logo",
    "renderer.hide_logo",
    "last_character",
    "last_landmarker",
    "onnx_provider",
    "camera_on",
    "character.id",
    "character.landmarker_id",
    "effects.auto_breath",
];
const LEGACY_SECTIONS: &[&str] = &["last_camera"];

fn field<T: DeserializeOwned>(
    table: &toml::Table,
    section: &str,
    key: &str,
    warnings: &mut Vec<String>,
) -> Option<T> {
    let full = if section.is_empty() {
        key.to_owned()
    } else {
        format!("{section}.{key}")
    };
    let value = table.get(key)?;
    match value.clone().try_into() {
        Ok(value) => Some(value),
        Err(_) => {
            warnings.push(format!("{full} has an invalid value; using its default"));
            None
        }
    }
}

fn section<T: DeserializeOwned + Default>(
    table: &toml::Table,
    name: &str,
    warnings: &mut Vec<String>,
) -> T {
    let Some(value) = table.get(name) else {
        return T::default();
    };
    match value.clone().try_into() {
        Ok(value) => value,
        Err(_) => {
            warnings.push(format!("[{name}] has an invalid value; using its defaults"));
            T::default()
        }
    }
}

/// Report the exact key when a hand-edited value has the wrong type. Section
/// deserialization also falls back, but its message cannot name the field.
fn validate_types(table: &toml::Table, warnings: &mut Vec<String>) {
    let defaults = Settings::default();
    for (section_name, value) in table {
        let Some(section) = value.as_table() else {
            continue;
        };
        for (name, raw) in section {
            let full = format!("{section_name}.{name}");
            let Some(expected) = defaults.lookup(&full) else {
                continue;
            };
            let valid = if expected == "true" || expected == "false" {
                raw.is_bool()
            } else if expected.parse::<u64>().is_ok() {
                raw.is_integer()
            } else if expected.parse::<f64>().is_ok() {
                raw.is_float() || raw.is_integer()
            } else {
                raw.is_str()
            };
            if !valid {
                warnings.push(format!("{full} has an invalid value; using its default"));
            }
        }
    }
}

fn is_folder_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':', '\0'])
}

fn folder(table: &toml::Table, key: &str, warnings: &mut Vec<String>) -> Option<String> {
    let name: String = field(table, "", key, warnings)?;
    if is_folder_name(&name) {
        Some(name)
    } else {
        warnings.push(format!(
            "{key} must be a folder name, not a path; using its default"
        ));
        None
    }
}

fn unsupported_version(table: &toml::Table) -> bool {
    table
        .get("version")
        .and_then(toml::Value::as_integer)
        .is_some_and(|version| version != 1)
}

pub(super) fn load(path: &Path) -> (Settings, bool, Vec<String>) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (Settings::default(), false, Vec::new());
        }
        Err(error) => {
            return (
                Settings::default(),
                true,
                vec![format!(
                    "cannot read {}: {error}; using defaults",
                    path.display()
                )],
            );
        }
    };
    let table: toml::Table = match toml::from_str(&text) {
        Ok(table) => table,
        Err(_) => {
            return (
                Settings::default(),
                true,
                vec![format!(
                    "corrupt TOML in {}; using defaults",
                    path.display()
                )],
            );
        }
    };
    if unsupported_version(&table) {
        return (
            Settings::default(),
            true,
            vec!["unsupported version; using defaults and preserving the file".into()],
        );
    }
    let mut warnings = Vec::new();
    validate_types(&table, &mut warnings);
    let legacy_camera_on: Option<bool> = field(&table, "", "camera_on", &mut warnings);
    let legacy_provider: Option<String> = field(&table, "", "onnx_provider", &mut warnings);
    let mut settings = Settings {
        version: field(&table, "", "version", &mut warnings).unwrap_or(1),
        debug: field(&table, "", "debug", &mut warnings).unwrap_or(false),
        model: field(&table, "", "model", &mut warnings).unwrap_or_default(),
        character: section(&table, "character", &mut warnings),
        background: section(&table, "background", &mut warnings),
        view: section(&table, "view", &mut warnings),
        camera: section(&table, "camera", &mut warnings),
        gpu: section(&table, "gpu", &mut warnings),
        renderer: section(&table, "renderer", &mut warnings),
        render: section(&table, "render", &mut warnings),
        effects: section(&table, "effects", &mut warnings),
        tracking: section(&table, "tracking", &mut warnings),
        performance: section(&table, "performance", &mut warnings),
        debug_settings: section(&table, "debug_settings", &mut warnings),
    };
    // Old installs kept duplicates at the top level. Canonical sections win;
    // a legacy value is carried over only when its canonical key is absent.
    if !table
        .get("camera")
        .and_then(toml::Value::as_table)
        .is_some_and(|camera| camera.contains_key("on"))
        && let Some(value) = legacy_camera_on
    {
        settings.camera.on = value;
    }
    if !table
        .get("gpu")
        .and_then(toml::Value::as_table)
        .is_some_and(|gpu| gpu.contains_key("landmarker"))
        && let Some(value) = legacy_provider
    {
        settings.gpu.landmarker = value;
    }
    let defaults = Settings::default();
    if settings.gpu.max_texture_dim == 0 {
        warnings.push(format!(
            "gpu.max_texture_dim must be at least 1; using {}",
            defaults.gpu.max_texture_dim
        ));
        settings.gpu.max_texture_dim = defaults.gpu.max_texture_dim;
    }
    if settings.render.max_render_height == 0 {
        warnings.push(format!(
            "render.max_render_height must be at least 1; using {}",
            defaults.render.max_render_height
        ));
        settings.render.max_render_height = defaults.render.max_render_height;
    }
    if settings.render.anisotropy == 0 || settings.render.anisotropy > 16 {
        warnings.push(format!(
            "render.anisotropy must be between 1 and 16; using {}",
            defaults.render.anisotropy
        ));
        settings.render.anisotropy = defaults.render.anisotropy;
    }
    if settings.camera.width == 0 || settings.camera.height == 0 {
        warnings.push("camera.width and camera.height must be at least 1; using defaults".into());
        if settings.camera.width == 0 {
            settings.camera.width = defaults.camera.width;
        }
        if settings.camera.height == 0 {
            settings.camera.height = defaults.camera.height;
        }
    }
    if settings.camera.fps == 0 {
        warnings.push(format!(
            "camera.fps must be at least 1; using {}",
            defaults.camera.fps
        ));
        settings.camera.fps = defaults.camera.fps;
    }
    if settings.camera.preview_width == 0 || settings.camera.preview_height == 0 {
        warnings.push(format!(
            "camera preview size must be at least 1; using {}x{}",
            defaults.camera.preview_width, defaults.camera.preview_height
        ));
        settings.camera.preview_width = defaults.camera.preview_width;
        settings.camera.preview_height = defaults.camera.preview_height;
    }
    if settings.view.window_width == 0 {
        warnings.push(format!(
            "view.window_width must be at least 1; using {}",
            defaults.view.window_width
        ));
        settings.view.window_width = defaults.view.window_width;
    }
    if settings.view.window_height == 0 {
        warnings.push(format!(
            "view.window_height must be at least 1; using {}",
            defaults.view.window_height
        ));
        settings.view.window_height = defaults.view.window_height;
    }
    for (name, value, default) in [
        (
            "performance.tracking_fps",
            settings.performance.tracking_fps,
            defaults.performance.tracking_fps,
        ),
        (
            "performance.render_fps",
            settings.performance.render_fps,
            defaults.performance.render_fps,
        ),
        (
            "performance.idle_render_fps",
            settings.performance.idle_render_fps,
            defaults.performance.idle_render_fps,
        ),
        (
            "performance.preview_fps",
            settings.performance.preview_fps,
            defaults.performance.preview_fps,
        ),
    ] {
        if value == 0 {
            warnings.push(format!("{name} must be at least 1; using {default}"));
            match name {
                "performance.tracking_fps" => settings.performance.tracking_fps = default,
                "performance.render_fps" => settings.performance.render_fps = default,
                "performance.idle_render_fps" => settings.performance.idle_render_fps = default,
                _ => settings.performance.preview_fps = default,
            }
        }
    }
    if settings.effects.blink_duration_ms == 0 {
        warnings.push(format!(
            "effects.blink_duration_ms must be at least 1; using {}",
            defaults.effects.blink_duration_ms
        ));
        settings.effects.blink_duration_ms = defaults.effects.blink_duration_ms;
    }
    if settings.effects.blink_interval_min_ms == 0 {
        warnings.push(format!(
            "effects.blink_interval_min_ms must be at least 1; using {}",
            defaults.effects.blink_interval_min_ms
        ));
        settings.effects.blink_interval_min_ms = defaults.effects.blink_interval_min_ms;
    }
    if settings.effects.blink_interval_max_ms < settings.effects.blink_interval_min_ms {
        warnings.push(format!(
            "effects.blink_interval_max_ms must be at least blink_interval_min_ms; using {}",
            settings.effects.blink_interval_min_ms
        ));
        settings.effects.blink_interval_max_ms = settings.effects.blink_interval_min_ms;
    }
    let mut provider_warnings = Vec::new();
    let _ = crate::config::parse_landmarker(
        &|key| (key == "gpu.landmarker").then(|| settings.gpu.landmarker.clone()),
        &mut provider_warnings,
    );
    warnings.extend(provider_warnings);
    (settings, true, warnings)
}

#[allow(dead_code)]
pub(crate) fn save(settings: &Settings, path: &Path) {
    let result = match std::fs::read_to_string(path) {
        Ok(text) if toml::from_str::<toml::Table>(&text).is_ok() => {
            let comments = comment_map();
            let values = updates(settings);
            let refs: Vec<(&str, String)> = values
                .iter()
                .map(|(key, value)| (*key, value.clone()))
                .collect();
            write_atomic(
                path,
                &patch_text(&text, &refs, &comments, LEGACY_KEYS, LEGACY_SECTIONS),
            )
        }
        _ => save_file(settings, path),
    };
    if let Err(error) = result {
        crate::diag!("settings: cannot save {}: {error}", path.display());
    }
}

fn comments() -> Vec<(&'static str, &'static str)> {
    vec![
        ("version", "# Settings file format. Leave this at 1."),
        ("debug", "# Show diagnostic output. Off for normal use."),
        (
            "model",
            "# Face model file under assets/model, for example mediapipe/face_landmarker_Nx3x256x256.onnx.",
        ),
        (
            "character.model_path",
            "# Optional direct path to a .model3.json file.",
        ),
        (
            "character.assets_root",
            "# Optional folder containing character and model assets.",
        ),
        ("background.path", "# Background image or video file path."),
        ("view.zoom", "# Character zoom level."),
        ("view.pan_x", "# Character pan X."),
        ("view.pan_y", "# Character pan Y."),
        (
            "view.window_width",
            "# Initial model window width in pixels.",
        ),
        (
            "view.window_height",
            "# Initial model window height in pixels.",
        ),
        (
            "camera.index",
            "# Camera index to use. [camera] on controls whether it starts.",
        ),
        (
            "camera.width",
            "# Requested capture width; the driver may negotiate another mode.",
        ),
        ("camera.height", "# Requested capture height."),
        (
            "camera.fps",
            "# Requested capture rate; the real rate is measured after 30 frames.",
        ),
        (
            "camera.format",
            "# MJPEG or YUYV; auto keeps the device default.",
        ),
        ("camera.on", "# Start the selected camera when Argon opens."),
        (
            "camera.preview_width",
            "# Camera preview width; the height follows a 16:9 ratio.",
        ),
        (
            "camera.preview_height",
            "# Camera preview height, kept at 16:9.",
        ),
        (
            "camera.preview_x",
            "# Last camera preview x position in pixels.",
        ),
        (
            "camera.preview_y",
            "# Last camera preview y position in pixels.",
        ),
        ("camera.no_camera", "# Debug: never open a camera."),
        (
            "camera.no_infer",
            "# Debug: stream camera frames without face tracking.",
        ),
        (
            "gpu.render",
            "# Optional render GPU index from --list-gpus.",
        ),
        (
            "gpu.landmarker",
            "# Face-tracking device: auto, cpu, cuda:N, directml:N, or a GPU name.",
        ),
        (
            "gpu.max_texture_dim",
            "# Largest texture edge; lower it to save VRAM.",
        ),
        ("renderer.show_fps", "# Show an FPS counter over the model."),
        (
            "renderer.low_fps_threshold",
            "# Flag the FPS counter below this rate. Balanced uses 24.",
        ),
        (
            "renderer.low_fps_warning",
            "# Color the counter when FPS is low.",
        ),
        (
            "render.max_render_height",
            "# Maximum render target height in pixels; caps zoomed render targets.",
        ),
        (
            "render.resize_debounce_ms",
            "# Delay before applying a zoomed render-target resize.",
        ),
        (
            "render.anisotropy",
            "# Anisotropic filtering level for render-owned samplers (1-16).",
        ),
        (
            "effects.auto_blink",
            "# Automatic blinking: auto, on, or off.",
        ),
        (
            "effects.blink_duration_ms",
            "# How long one blink takes, in milliseconds.",
        ),
        (
            "effects.blink_interval_min_ms",
            "# Shortest wait between blinks, in milliseconds.",
        ),
        (
            "effects.blink_interval_max_ms",
            "# Longest wait between blinks, in milliseconds.",
        ),
        (
            "tracking.min_detection_confidence",
            "# Minimum confidence before a face is accepted.",
        ),
        (
            "tracking.face_presence_acquire",
            "# Confidence needed to acquire tracking.",
        ),
        (
            "tracking.face_presence_lose",
            "# Confidence below which tracking may be lost.",
        ),
        (
            "tracking.lose_grace_ms",
            "# Grace period before losing a face.",
        ),
        ("tracking.min_face_area", "# Smallest accepted face area."),
        ("tracking.max_face_area", "# Largest accepted face area."),
        (
            "tracking.min_eye_face_ratio",
            "# Smallest accepted eye-to-face ratio.",
        ),
        (
            "tracking.max_eye_face_ratio",
            "# Largest accepted eye-to-face ratio.",
        ),
        (
            "tracking.max_head_deg_per_s",
            "# Maximum believable head rotation speed.",
        ),
        (
            "tracking.max_channel_jump",
            "# Maximum believable jump between tracking values.",
        ),
        (
            "tracking.dropout_hold_ms",
            "# How long a rejected face may be ridden over.",
        ),
        (
            "tracking.stale_ms",
            "# Age at which tracking data is considered stale.",
        ),
        (
            "tracking.ramp_in_ms",
            "# Fade-in time when tracking starts.",
        ),
        (
            "tracking.ramp_out_ms",
            "# Fade-out time when tracking stops.",
        ),
        (
            "tracking.roi_smoothing",
            "# Smooth the face search region between frames.",
        ),
        (
            "tracking.roi_move_threshold",
            "# How far the search region must move before updating.",
        ),
        (
            "tracking.eye_close_raw",
            "# Raw eyelid height at or below this counts as a full blink.",
        ),
        (
            "tracking.infer_body",
            "# Derive body mappings without a sidecar.",
        ),
        (
            "tracking.filter.preset",
            "# Motion smoothing: off, low, medium, or high.",
        ),
        (
            "tracking.filter.head_min_cutoff",
            "# Head smoothing cutoff override in Hz.",
        ),
        (
            "tracking.filter.head_beta",
            "# Head smoothing beta override.",
        ),
        (
            "tracking.filter.gaze_min_cutoff",
            "# Gaze smoothing cutoff override in Hz.",
        ),
        (
            "tracking.filter.gaze_beta",
            "# Gaze smoothing beta override.",
        ),
        (
            "tracking.filter.mouth_min_cutoff",
            "# Mouth smoothing cutoff override in Hz.",
        ),
        (
            "tracking.filter.mouth_beta",
            "# Mouth smoothing beta override.",
        ),
        (
            "tracking.filter.eyes_min_cutoff",
            "# Eye smoothing cutoff override in Hz.",
        ),
        (
            "tracking.filter.eyes_beta",
            "# Eye smoothing beta override.",
        ),
        (
            "tracking.filter.brows_min_cutoff",
            "# Brow smoothing cutoff override in Hz.",
        ),
        (
            "tracking.filter.brows_beta",
            "# Brow smoothing beta override.",
        ),
        (
            "performance.tracking_fps",
            "# Face-tracking rate per second.",
        ),
        (
            "performance.render_fps",
            "# Model render rate while tracking.",
        ),
        (
            "performance.idle_render_fps",
            "# Model render rate when idle.",
        ),
        ("performance.preview_fps", "# Camera preview rate."),
        ("debug_settings.profile", "# Print GPU allocation reports."),
        (
            "debug_settings.tracking_metrics",
            "# Print periodic tracking metrics.",
        ),
        (
            "debug_settings.tracking_probe",
            "# Write detailed tracking probes.",
        ),
    ]
}

fn comment_map() -> std::collections::BTreeMap<&'static str, &'static str> {
    comments().into_iter().collect()
}

fn string(_name: &str, value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn optional<T: std::fmt::Display>(value: Option<T>) -> Option<String> {
    value.map(|value| value.to_string())
}

fn updates(settings: &Settings) -> Vec<(&'static str, String)> {
    let t = &settings.tracking;
    let f = &t.filter;
    let mut values = vec![
        ("version", settings.version.to_string()),
        ("debug", settings.debug.to_string()),
        ("model", string("", &settings.model)),
        (
            "character.model_path",
            string("", &settings.character.model_path),
        ),
        (
            "character.assets_root",
            string("", &settings.character.assets_root),
        ),
        ("background.path", string("", &settings.background.path)),
        ("view.zoom", settings.view.zoom.to_string()),
        ("view.pan_x", settings.view.pan_x.to_string()),
        ("view.pan_y", settings.view.pan_y.to_string()),
        ("view.window_width", settings.view.window_width.to_string()),
        (
            "view.window_height",
            settings.view.window_height.to_string(),
        ),
        ("camera.index", settings.camera.index.to_string()),
        ("camera.width", settings.camera.width.to_string()),
        ("camera.height", settings.camera.height.to_string()),
        ("camera.fps", settings.camera.fps.to_string()),
        ("camera.format", string("", &settings.camera.format)),
        ("camera.on", settings.camera.on.to_string()),
        (
            "camera.preview_width",
            settings.camera.preview_width.to_string(),
        ),
        (
            "camera.preview_height",
            settings.camera.preview_height.to_string(),
        ),
        ("camera.no_camera", settings.camera.no_camera.to_string()),
        ("camera.no_infer", settings.camera.no_infer.to_string()),
        (
            "gpu.max_texture_dim",
            settings.gpu.max_texture_dim.to_string(),
        ),
        ("gpu.landmarker", string("", &settings.gpu.landmarker)),
        ("renderer.show_fps", settings.renderer.show_fps.to_string()),
        (
            "renderer.low_fps_threshold",
            settings.renderer.low_fps_threshold.to_string(),
        ),
        (
            "renderer.low_fps_warning",
            settings.renderer.low_fps_warning.to_string(),
        ),
        (
            "render.max_render_height",
            settings.render.max_render_height.to_string(),
        ),
        (
            "render.resize_debounce_ms",
            settings.render.resize_debounce_ms.to_string(),
        ),
        ("render.anisotropy", settings.render.anisotropy.to_string()),
        (
            "effects.auto_blink",
            string("", &settings.effects.auto_blink),
        ),
        (
            "effects.blink_duration_ms",
            settings.effects.blink_duration_ms.to_string(),
        ),
        (
            "effects.blink_interval_min_ms",
            settings.effects.blink_interval_min_ms.to_string(),
        ),
        (
            "effects.blink_interval_max_ms",
            settings.effects.blink_interval_max_ms.to_string(),
        ),
        (
            "tracking.min_detection_confidence",
            t.min_detection_confidence.to_string(),
        ),
        (
            "tracking.face_presence_acquire",
            t.face_presence_acquire.to_string(),
        ),
        (
            "tracking.face_presence_lose",
            t.face_presence_lose.to_string(),
        ),
        ("tracking.lose_grace_ms", t.lose_grace_ms.to_string()),
        ("tracking.min_face_area", t.min_face_area.to_string()),
        ("tracking.max_face_area", t.max_face_area.to_string()),
        (
            "tracking.min_eye_face_ratio",
            t.min_eye_face_ratio.to_string(),
        ),
        (
            "tracking.max_eye_face_ratio",
            t.max_eye_face_ratio.to_string(),
        ),
        (
            "tracking.max_head_deg_per_s",
            t.max_head_deg_per_s.to_string(),
        ),
        ("tracking.max_channel_jump", t.max_channel_jump.to_string()),
        ("tracking.dropout_hold_ms", t.dropout_hold_ms.to_string()),
        ("tracking.stale_ms", t.stale_ms.to_string()),
        ("tracking.ramp_in_ms", t.ramp_in_ms.to_string()),
        ("tracking.ramp_out_ms", t.ramp_out_ms.to_string()),
        ("tracking.roi_smoothing", t.roi_smoothing.to_string()),
        (
            "tracking.roi_move_threshold",
            t.roi_move_threshold.to_string(),
        ),
        ("tracking.eye_close_raw", t.eye_close_raw.to_string()),
        ("tracking.infer_body", t.infer_body.to_string()),
        ("tracking.filter.preset", string("", &f.preset)),
        (
            "performance.tracking_fps",
            settings.performance.tracking_fps.to_string(),
        ),
        (
            "performance.render_fps",
            settings.performance.render_fps.to_string(),
        ),
        (
            "performance.idle_render_fps",
            settings.performance.idle_render_fps.to_string(),
        ),
        (
            "performance.preview_fps",
            settings.performance.preview_fps.to_string(),
        ),
        (
            "debug_settings.profile",
            settings.debug_settings.profile.to_string(),
        ),
        (
            "debug_settings.tracking_metrics",
            settings.debug_settings.tracking_metrics.to_string(),
        ),
        (
            "debug_settings.tracking_probe",
            settings.debug_settings.tracking_probe.to_string(),
        ),
    ];
    // Optional values are written only when present; a missing key keeps the
    // default, which is what the user sees in the Advanced panel.
    for (key, value) in [
        ("camera.preview_x", optional(settings.camera.preview_x)),
        ("camera.preview_y", optional(settings.camera.preview_y)),
        ("gpu.render", optional(settings.gpu.render)),
        (
            "tracking.filter.head_min_cutoff",
            optional(f.head_min_cutoff),
        ),
        ("tracking.filter.head_beta", optional(f.head_beta)),
        (
            "tracking.filter.gaze_min_cutoff",
            optional(f.gaze_min_cutoff),
        ),
        ("tracking.filter.gaze_beta", optional(f.gaze_beta)),
        (
            "tracking.filter.mouth_min_cutoff",
            optional(f.mouth_min_cutoff),
        ),
        ("tracking.filter.mouth_beta", optional(f.mouth_beta)),
        (
            "tracking.filter.eyes_min_cutoff",
            optional(f.eyes_min_cutoff),
        ),
        ("tracking.filter.eyes_beta", optional(f.eyes_beta)),
        (
            "tracking.filter.brows_min_cutoff",
            optional(f.brows_min_cutoff),
        ),
        ("tracking.filter.brows_beta", optional(f.brows_beta)),
    ] {
        if let Some(value) = value {
            values.push((key, value));
        }
    }
    values
}

#[allow(dead_code)]
pub(super) fn save_file(settings: &Settings, path: &Path) -> io::Result<()> {
    if settings.version != 1 {
        return Err(io::Error::other("unsupported settings version"));
    }
    write_file(settings, path, false)
}

/// Factory reset is the only path allowed to replace an unsupported version.
fn write_file(settings: &Settings, path: &Path, force: bool) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    match std::fs::read(path) {
        Ok(bytes) => {
            let parsed = std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| toml::from_str::<toml::Table>(text).ok());
            match parsed {
                Some(table) if unsupported_version(&table) && !force => {
                    return Err(io::Error::other(
                        "unsupported settings version; preserving original file",
                    ));
                }
                None => {
                    std::fs::copy(path, dir.join("settings.toml.corrupt"))?;
                }
                _ => {}
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let comments = comment_map();
    let values = updates(settings);
    let refs: Vec<(&str, String)> = values
        .iter()
        .map(|(key, value)| (*key, value.clone()))
        .collect();
    let text = patch_text("", &refs, &comments, LEGACY_KEYS, LEGACY_SECTIONS);
    write_atomic(path, &text)
}
