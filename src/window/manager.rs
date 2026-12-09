use std::{
    collections::{BTreeMap, HashMap},
    error::Error,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use egui_winit::egui::epaint::ClippedPrimitive;
use winit::{
    event_loop::EventLoopProxy,
    window::{Window, WindowId},
};

use crate::logging::Trace;
use crate::model::ModelScene;
use crate::ort::service::CameraService;
use crate::ort::source::ModeInfo;
use crate::renderer::{GpuContext, SurfaceTarget};
use crate::settings::{Keybind, SettingsStore};
use crate::ui::{DeviceList, Tab, UiState};

use super::camera_view::CameraView;
use super::events::UserEvent;
use super::fps::FpsCounter;

#[derive(Debug, Clone)]
pub(super) struct ModelEntry {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub picture: Option<PathBuf>,
}

/// One selectable ONNX landmarker. `id` is the persisted relative path and
/// `label` is what the dropdown shows.
#[derive(Debug, Clone)]
pub(super) struct LandmarkerEntry {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
}

pub(super) enum Content {
    /// No surface yet; cheap window for future UI/dialog use.
    Empty,
    Model {
        target: SurfaceTarget,
        // boxed: ModelScene is far larger than the other variants' payloads
        scene: Option<Box<ModelScene>>,
    },
    Camera {
        target: SurfaceTarget,
        view: Box<CameraView>,
    },
}

pub(super) struct WindowState {
    pub(super) window: Arc<Window>,
    pub(super) content: Content,
}

/// Spec for the first window, applied in `resumed` (windows can only be
/// created on the event loop thread).
pub(super) struct MainSpec {
    pub(super) title: String,
    pub(super) size: (u32, u32),
    pub(super) model_path: Option<String>,
}

pub struct WindowManager {
    pub(super) ctx: GpuContext,
    pub(super) main: Option<MainSpec>,
    pub(super) main_id: Option<WindowId>,
    pub(super) windows: HashMap<WindowId, WindowState>,
    pub(super) camera: CameraService,
    pub(super) camera_shutdown_attempted: bool,
    pub(super) max_texture_dim: u32,
    /// Shared camera snapshot the UI reads; the camera notify callback writes it.
    pub(super) hub: UiHub,
    pub(super) proxy: EventLoopProxy<UserEvent>,
    pub(super) ui: UiState,
    pub(super) egui_state: Option<egui_winit::State>,
    pub(super) egui_renderer: Option<egui_wgpu::Renderer>,
    pub(super) model_format: Option<wgpu::TextureFormat>,
    pub(super) enumerating: bool,
    pub(super) enumerated: bool,
    pub(super) pending_primitives: Option<(Vec<ClippedPrimitive>, egui::TexturesDelta)>,
    pub(super) main_window: Option<Arc<Window>>,
    pub(super) settings: SettingsStore,
    /// Shared ONNX runtime choice; the camera setup closure reads it each Start.
    pub(super) runtime: crate::ort::runtime::RuntimeChoice,
    /// Set by a UI Start; the next Running status records the device.
    pub(super) pending_save_on_run: bool,
    /// A saved camera was missing at launch; cleared once the user starts one.
    pub(super) saved_camera_missing: bool,
    /// Timestamp of the last presented main-window frame, used to derive frame `dt`.
    pub(super) last_frame: Option<std::time::Instant>,
    /// Deadline of the next presented frame; input-driven redraws cannot move it.
    pub(super) next_frame: Option<std::time::Instant>,
    /// A scheduled redraw is in flight; do not request the same slot twice.
    pub(super) frame_requested: bool,
    /// FPS readout for the character preview.
    pub(super) model_fps: FpsCounter,
    pub(super) panning: bool,
    pub(super) last_cursor: Option<(f64, f64)>,
    pub(super) cursor_pos: (f64, f64),
    pub(super) view_zoom: f32,
    pub(super) view_pan: (f32, f32),
    /// Debug-only periodic tracking metrics; off in normal use.
    pub(super) tracking_metrics: bool,
    /// Optional debug trace of presented frames.
    pub(super) frame_trace: Trace,
    pub(super) asset_root: Option<PathBuf>,
    pub(super) model_entries: Vec<ModelEntry>,
    pub(super) landmarkers: Vec<LandmarkerEntry>,
    pub(super) model_scan_fingerprint: u64,
    pub(super) model_slot: crate::ort::ModelSlot,
    pub(super) landmarker_loading: Option<String>,
    pub(super) landmarker_error: Option<String>,
    pub(super) landmarker_missing: Option<String>,
    pub(super) active_model: Option<String>,
    pub(super) model_loading: Option<String>,
    pub(super) model_load_error: Option<(String, String)>,
    pub(super) expression_defaults: BTreeMap<String, Keybind>,
    pub(super) expression_rows: Vec<(String, String)>,
    pub(super) pending_conflict: Option<(usize, String, crate::settings::Keybind)>,
    pub(super) active_expressions: Vec<String>,
    pub(super) camera_modes: Vec<ModeInfo>,
    pub(super) mode_device: Option<u32>,
    pub(super) probing_modes: bool,
    /// A background picker is open; do not open a second one.
    pub(super) picking_background: bool,
}

/// Live camera data shared between the camera notify callback and the UI.
#[derive(Clone, Default)]
pub struct UiHub {
    pub devices: Arc<Mutex<DeviceList>>,
}

fn ui_from_env() -> UiState {
    let mut ui = UiState::default();
    if std::env::var_os("ARGON_UI_OPEN").is_some() {
        ui.settings_open = true;
    }
    match std::env::var("ARGON_UI_TAB").as_deref() {
        Ok("model") => ui.tab = Tab::Model,
        Ok("model-settings") => ui.tab = Tab::ModelSettings,
        Ok("app-settings") => ui.tab = Tab::AppSettings,
        _ => {}
    }
    if std::env::var_os("ARGON_UI_RESET").is_some() {
        ui.reset_confirming = true;
    }
    if std::env::var_os("ARGON_UI_CAPTURE").is_some() {
        ui.capturing_clear_all = true;
    }
    ui
}

impl WindowManager {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        ctx: GpuContext,
        camera: CameraService,
        max_texture_dim: u32,
        hub: UiHub,
        proxy: EventLoopProxy<UserEvent>,
        settings: SettingsStore,
        runtime: crate::ort::runtime::RuntimeChoice,
        model_slot: crate::ort::ModelSlot,
    ) -> std::io::Result<Self> {
        let debug = settings.settings.debug;
        let asset_root = crate::assets::root(
            (!settings.settings.character.assets_root.is_empty())
                .then_some(settings.settings.character.assets_root.as_str()),
        )?;
        let view_zoom = settings.settings.view.zoom;
        let view_pan = (settings.settings.view.pan_x, settings.settings.view.pan_y);
        let adapter = ctx.adapter.get_info();
        crate::diag!(
            "{} {} ({:?})  window {}x{}",
            crate::logging::tag::RENDER,
            adapter.name,
            adapter.backend,
            settings.settings.view.window_width,
            settings.settings.view.window_height
        );
        let mut manager = Self {
            ctx,
            main: None,
            main_id: None,
            windows: HashMap::new(),
            camera,
            camera_shutdown_attempted: false,
            max_texture_dim,
            hub,
            proxy,
            ui: ui_from_env(),
            egui_state: None,
            egui_renderer: None,
            model_format: None,
            enumerating: false,
            enumerated: false,
            pending_primitives: None,
            main_window: None,
            settings,
            runtime,
            pending_save_on_run: false,
            saved_camera_missing: false,
            last_frame: None,
            next_frame: None,
            frame_requested: false,
            model_fps: FpsCounter::new(),
            panning: false,
            last_cursor: None,
            cursor_pos: (0.0, 0.0),
            view_zoom,
            view_pan,
            tracking_metrics: false,
            frame_trace: Trace::from_env(debug, "ARGON_FRAME_TRACE"),
            asset_root,
            model_entries: Vec::new(),
            landmarkers: Vec::new(),
            model_scan_fingerprint: 0,
            model_slot,
            landmarker_loading: None,
            landmarker_error: None,
            landmarker_missing: None,
            active_model: None,
            model_loading: None,
            model_load_error: None,
            expression_defaults: BTreeMap::new(),
            expression_rows: Vec::new(),
            pending_conflict: None,
            active_expressions: Vec::new(),
            camera_modes: Vec::new(),
            mode_device: None,
            probing_modes: false,
            picking_background: false,
        };
        if matches!(manager.ui.tab, Tab::Model | Tab::ModelSettings) {
            manager.refresh_models(true);
        }
        Ok(manager)
    }

    pub(super) fn main_window(&self) -> Arc<Window> {
        self.main_window
            .clone()
            .expect("main window exists once resumed")
    }

    /// The first window renders the optional model; closing it exits the app.
    pub fn set_main_window(
        &mut self,
        title: impl Into<String>,
        width: u32,
        height: u32,
        model_path: Option<&str>,
    ) {
        let size = std::env::var("ARGON_UI_SIZE")
            .ok()
            .and_then(|value| {
                let (width, height) = value.split_once('x')?;
                Some((width.parse().ok()?, height.parse().ok()?))
            })
            .unwrap_or((width, height));
        self.main = Some(MainSpec {
            title: title.into(),
            size,
            model_path: model_path.map(str::to_owned),
        });
    }

    /// With no model to render at launch, point the user at the Models tab.
    pub fn open_models_tab(&mut self) {
        self.ui.settings_open = true;
        self.ui.tab = Tab::Model;
    }

    /// Turn on periodic tracking metrics for the loaded model.
    pub fn enable_tracking_metrics(&mut self) {
        self.tracking_metrics = true;
    }

    /// Recorded when a saved camera could not be found at launch; shown in the
    /// Camera tab until the user picks a device.
    pub fn note_saved_camera_missing(&mut self) {
        self.saved_camera_missing = true;
    }

    /// Rescan the resolved character folder. Called when the Model tab gains
    /// focus, not on every rendered frame.
    pub(super) fn refresh_models(&mut self, force: bool) {
        let fingerprint = self.model_scan_fingerprint();
        if !force && fingerprint == self.model_scan_fingerprint {
            return;
        }
        let entries = self
            .asset_root
            .as_ref()
            .map(|root| crate::assets::scan::scan_characters(&root.join("character")))
            .unwrap_or_default();
        self.model_entries = entries
            .into_iter()
            .filter_map(|entry| match entry {
                crate::assets::scan::Entry::Valid { id, path, .. } => Some(ModelEntry {
                    name: id.clone(),
                    id,
                    picture: crate::assets::scan::find_thumbnail(&path),
                    path,
                }),
                crate::assets::scan::Entry::Rejected { .. } => None,
            })
            .collect();
        self.landmarkers = self
            .asset_root
            .as_ref()
            .map(|root| crate::ort::discovery::scan(&root.join("model")))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|entry| match entry {
                crate::assets::scan::Entry::Valid {
                    id,
                    display_name,
                    path,
                } => Some(LandmarkerEntry {
                    id,
                    label: display_name,
                    path,
                }),
                crate::assets::scan::Entry::Rejected { .. } => None,
            })
            .collect();
        self.model_scan_fingerprint = fingerprint;
        crate::diag!(
            "{} rescanned character and landmarker folders",
            crate::logging::tag::DEBUG_MODEL
        );
    }

    fn model_scan_fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        fn hash_dir(
            path: &std::path::Path,
            hasher: &mut std::collections::hash_map::DefaultHasher,
        ) {
            let mut entries: Vec<_> = std::fs::read_dir(path)
                .into_iter()
                .flatten()
                .filter_map(|entry| entry.ok())
                .collect();
            entries.sort_by_key(|entry| entry.file_name());
            for entry in entries {
                let name = entry.file_name().to_string_lossy().into_owned();
                let meta = entry.metadata().ok();
                let modified = meta
                    .as_ref()
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                let len = meta.as_ref().map(|meta| meta.len()).unwrap_or(0);
                let is_dir = meta.as_ref().map(|meta| meta.is_dir()).unwrap_or(false);
                name.hash(hasher);
                modified.hash(hasher);
                len.hash(hasher);
                is_dir.hash(hasher);
                if is_dir {
                    // Character models live one level down.
                    let mut children: Vec<_> = std::fs::read_dir(entry.path())
                        .into_iter()
                        .flatten()
                        .filter_map(|child| child.ok())
                        .collect();
                    children.sort_by_key(|child| child.file_name());
                    for child in children {
                        child.file_name().to_string_lossy().hash(hasher);
                        let child_meta = child.metadata().ok();
                        let child_modified = child_meta
                            .as_ref()
                            .and_then(|meta| meta.modified().ok())
                            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_nanos())
                            .unwrap_or(0);
                        let child_len = child_meta.as_ref().map(|meta| meta.len()).unwrap_or(0);
                        child_modified.hash(hasher);
                        child_len.hash(hasher);
                    }
                }
            }
        }

        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for dir in ["character", "model"] {
            let Some(root) = self.asset_root.as_ref() else {
                dir.hash(&mut hasher);
                continue;
            };
            dir.hash(&mut hasher);
            hash_dir(&root.join(dir), &mut hasher);
        }
        hasher.finish()
    }

    /// A saved face model was not found at launch; the UI shows it until the
    /// user picks another model.
    pub fn note_saved_model_missing(&mut self, id: &str) {
        self.landmarker_missing = Some(id.to_owned());
    }

    /// Remember which loaded model owns the current scene and its key defaults.
    pub(super) fn note_active_model(&mut self, id: Option<String>, path: Option<&std::path::Path>) {
        self.active_model = id.clone();
        self.active_expressions.clear();
        self.expression_defaults.clear();
        if let (Some(id), Some(path)) = (id, path) {
            let bundle = crate::model::ModelBundle::load(path);
            self.expression_rows = bundle
                .expressions
                .iter()
                .map(|expression| (expression.name.clone(), expression.file.clone()))
                .collect();
            self.expression_defaults = bundle.expression_keys(&id);
            self.settings
                .keybinds
                .rebuild_owners_with(&self.expression_defaults);
        }
    }

    pub fn camera_shutdown_attempted(&self) -> bool {
        self.camera_shutdown_attempted
    }

    pub(super) fn refresh_preview_subscription(&self) {
        self.camera.subscribe_preview(
            self.windows
                .values()
                .any(|state| matches!(state.content, Content::Camera { .. })),
        );
    }

    pub(super) fn build_camera_window(
        ctx: &GpuContext,
        window: &Arc<Window>,
        preview_interval: std::time::Duration,
        show_fps: bool,
        low_fps_threshold: u32,
        low_fps_warning: bool,
    ) -> Result<(SurfaceTarget, CameraView), Box<dyn Error>> {
        let target = SurfaceTarget::new(ctx, window)?;
        let view = CameraView::new(
            ctx,
            target.format(),
            preview_interval,
            show_fps,
            low_fps_threshold,
            low_fps_warning,
        )?;
        Ok((target, view))
    }
}
