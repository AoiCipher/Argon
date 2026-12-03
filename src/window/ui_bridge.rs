use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::diag;
use crate::model::toggle_expression;
use crate::ort::service::{State, Status};
use crate::settings::{Keybind, KeybindStore, LastCamera, SessionFile, Settings, settings_path};
use crate::ui::{
    AppSnapshot, AppSwitch, AppSwitchState, DeviceList, ExpressionSnapshot, RuntimeInfo, UiAction,
    UiState,
};

use super::events::{UserEvent, WindowKind};
use super::manager::{Content, WindowManager};
use super::startup::selected_device_index;

const SMOOTHING: [&str; 4] = ["off", "low", "medium", "high"];
const BLINK_THRESHOLDS: [f32; 5] = [0.03, 0.06, 0.10, 0.16, 0.25];
const PRESETS: [&str; 3] = ["Battery saver", "Balanced", "Smooth"];
const TEXTURE_PRESETS: [(u32, &str); 4] = [
    (1024, "Low · 1024 px"),
    (2048, "Medium · 2048 px"),
    (4096, "High · 4096 px"),
    (8192, "Maximum · 8192 px"),
];

/// egui supplies focus-only keys everywhere. Global-safe keys are polled by the
/// window loop on Windows; elsewhere egui is their only source and they work
/// while Argon is focused.
fn egui_binding(binding: &Keybind) -> bool {
    binding.focus_only() || (cfg!(not(windows)) && binding.global_safe())
}

impl WindowManager {
    /// Collect egui input, draw the UI, and stash the tessellated output for
    /// the model render pass. Runs before the `windows` mutable borrow.
    pub(super) fn run_ui_frame(&mut self) {
        let status = self.camera.status();
        let runtime_info = self.runtime_info(&status);
        let window = self.main_window();
        self.ui.background_path = self.settings.settings.background.path.clone();
        self.ui.background_missing = !self.ui.background_path.is_empty()
            && !std::path::Path::new(&self.ui.background_path).exists();
        let mut ui_state = self.ui.clone();
        ui_state.saved_camera_missing = self.saved_camera_missing;
        let preview_open = self
            .windows
            .values()
            .any(|state| matches!(state.content, Content::Camera { .. }));
        // A UI Start recorded its intent; the first Running status persists the choice.
        if self.pending_save_on_run
            && let State::Running { device, .. } = &status.state
        {
            self.pending_save_on_run = false;
            let device_index = device.index;
            let name = self
                .hub
                .devices
                .lock()
                .ok()
                .and_then(|devices| devices.name_of(device_index));
            self.settings.set_last_camera(
                LastCamera {
                    index: Some(device_index),
                    name,
                },
                true,
            );
        }
        let renderer = &self.settings.settings.renderer;
        let model_fps = renderer
            .show_fps
            .then(|| self.model_fps.frame(Instant::now()))
            .flatten();
        let warning = model_fps
            .filter(|fps| {
                super::fps::is_low(*fps, renderer.low_fps_threshold, renderer.low_fps_warning)
            })
            .map_or(0.0, |_| super::fps::warning_intensity());
        let mut devices = self.device_snapshot(&status);
        devices.preview_open = preview_open;
        let models = self.model_snapshot();
        let expressions = self.expression_snapshot(&ui_state);
        let app = self.app_snapshot(&runtime_info);
        let Some(egui_state) = self.egui_state.as_mut() else {
            return;
        };
        let raw = egui_state.take_egui_input(&window);
        let mut actions = Vec::new();
        let mut in_app_keys = Vec::new();
        let full = egui_state.egui_ctx().run_ui(raw, |ctx| {
            actions = crate::ui::show(
                ctx,
                &ui_state,
                &status,
                &devices,
                &runtime_info,
                &models,
                &expressions,
                &app,
            );
            ctx.input(|input| {
                for key in &input.keys_down {
                    let binding = Keybind::from_egui(*key, &input.modifiers);
                    if egui_binding(&binding) {
                        in_app_keys.push(binding.display());
                    }
                }
            });
            crate::ui::fps(ctx, model_fps, warning);
        });
        egui_state.handle_platform_output(&window, full.platform_output);
        if let Some(output) = full.viewport_output.get(&egui::ViewportId::ROOT) {
            // A zero delay means egui wants an immediate repaint (e.g. during
            // the Area fade-in). Honor it or the popup freezes at ~9% opacity.
            if output.repaint_delay.is_zero() {
                window.request_redraw();
            } else {
                egui_state
                    .egui_ctx()
                    .request_repaint_after(output.repaint_delay);
            }
        }
        let primitives = egui_state
            .egui_ctx()
            .tessellate(full.shapes, full.pixels_per_point);
        self.pending_primitives = Some((primitives, full.textures_delta));
        for display in in_app_keys {
            self.apply_binding(&Keybind::parse(&display).unwrap_or_default());
        }
        self.apply(actions);
    }

    /// First show of the Camera tab enumerates once; Rescan enumerates again.
    pub(super) fn enumerate_devices(&mut self) {
        if self.enumerating {
            return;
        }
        self.enumerating = true;
        if let Some(devices) = self.hub.devices.lock().ok().as_mut() {
            devices.scanning = true;
        }
        let camera = self.camera.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = camera
                .list_devices()
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|error| error.to_string())
                .and_then(|inner| inner);
            let devices = match result {
                Ok(list) => Ok(list
                    .into_iter()
                    .map(|device| (device.name, device.index))
                    .collect()),
                Err(error) => Err(error),
            };
            let _ = proxy.send_event(UserEvent::Devices(devices));
        });
    }

    /// Mode discovery always goes through the camera owner thread; Windows MF
    /// cannot tolerate a second device handle while a stream is active.
    pub(super) fn probe_modes(&mut self, index: u32) {
        if self.probing_modes {
            return;
        }
        self.probing_modes = true;
        if let Some(devices) = self.hub.devices.lock().ok().as_mut() {
            devices.probing_modes = true;
        }
        let camera = self.camera.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = camera
                .list_modes(index)
                .recv_timeout(Duration::from_secs(5))
                .unwrap_or_else(|error| Err(error.to_string()));
            let _ = proxy.send_event(UserEvent::Modes { index, result });
        });
    }

    fn device_snapshot(&self, status: &Status) -> DeviceList {
        let mut devices = self
            .hub
            .devices
            .lock()
            .map(|devices| devices.clone())
            .unwrap_or_default();
        devices.on = self.settings.settings.camera.on;
        devices.modes = self
            .camera_modes
            .iter()
            .map(|mode| mode.label.clone())
            .collect();
        let camera = &self.settings.settings.camera;
        devices.selected_mode = self.camera_modes.iter().position(|mode| {
            mode.width == camera.width
                && mode.height == camera.height
                && mode.fps == camera.fps
                && mode.format == camera.format
        });
        devices.probing_modes = self.probing_modes;
        devices.measured_fps = match &status.state {
            State::Running { measured_fps, .. } => measured_fps.map(|fps| fps.round() as u32),
            _ => None,
        };
        devices
    }

    fn model_snapshot(&self) -> crate::ui::ModelSnapshot {
        let load_error = self.model_load_error.as_ref();
        crate::ui::ModelSnapshot {
            items: self
                .model_entries
                .iter()
                .map(|entry| crate::ui::ModelInfo {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    picture: entry
                        .picture
                        .as_ref()
                        .map(|path| path.display().to_string()),
                    load_error: load_error
                        .filter(|(id, _)| id == &entry.id)
                        .map(|(_, reason)| reason.clone()),
                })
                .collect(),
            selected: self
                .ui
                .selected_model
                .or_else(|| {
                    self.active_model
                        .as_deref()
                        .and_then(|id| self.model_position(id))
                })
                .or_else(|| {
                    self.settings
                        .session
                        .last_character
                        .as_deref()
                        .and_then(|id| self.model_position(id))
                }),
            active: self.active_model.clone(),
            loading: self.model_loading.clone(),
        }
    }

    fn model_position(&self, id: &str) -> Option<usize> {
        self.model_entries.iter().position(|entry| entry.id == id)
    }

    fn expression_snapshot(&self, state: &UiState) -> ExpressionSnapshot {
        let model = state
            .selected_model
            .and_then(|position| self.model_entries.get(position))
            .map(|entry| entry.id.clone())
            .or_else(|| self.active_model.clone())
            .unwrap_or_default();
        let usable = self.active_model.as_deref() == Some(model.as_str());
        let defaults = &self.expression_defaults;
        let rows = if usable {
            self.expression_rows
                .iter()
                .map(|(name, file)| {
                    let binding = self.settings.keybinds.binding(&model, file, defaults);
                    let conflict = self
                        .settings
                        .keybinds
                        .conflicts(&model, file, &binding)
                        .iter()
                        .map(|(owner_model, owner_file)| format!("{owner_model} · {owner_file}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    crate::ui::ExpressionRow {
                        name: name.clone(),
                        file: file.clone(),
                        key: binding.label(),
                        bound: !binding.key.is_empty(),
                        active: self.active_expressions.contains(file),
                        conflict: (!conflict.is_empty()).then_some(conflict),
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        ExpressionSnapshot {
            model,
            rows,
            capturing: state.capturing_expression,
            capturing_clear_all: state.capturing_clear_all,
            conflict: if state.key_conflict.is_empty() {
                None
            } else {
                Some(state.key_conflict.clone())
            },
            clear_all_key: self.settings.keybinds.clear_all().label(),
            clear_all_error: state.clear_all_error.clone(),
            search: state.expression_search.clone(),
        }
    }

    fn app_snapshot(&self, runtime: &RuntimeInfo) -> AppSnapshot {
        let settings = &self.settings.settings;
        let mut run_on_reason = runtime.lock_reason.clone();
        if !runtime.fallback_reason.is_empty() {
            if !run_on_reason.is_empty() {
                run_on_reason.push(' ');
            }
            run_on_reason.push_str(&runtime.fallback_reason);
        }
        AppSnapshot {
            run_on_options: runtime.options.clone(),
            run_on_selected: runtime.selected,
            run_on_reason,
            landmarker_options: self
                .landmarkers
                .iter()
                .map(|entry| entry.label.clone())
                .collect(),
            landmarker_selected: {
                let selected_id = if self.settings.settings.model.is_empty() {
                    self.settings.session.last_landmarker.as_deref()
                } else {
                    Some(self.settings.settings.model.as_str())
                };
                selected_id
                    .and_then(|id| self.landmarkers.iter().position(|entry| entry.id == id))
                    .or_else(|| (!self.landmarkers.is_empty()).then_some(0))
            },
            landmarker_loading: self.landmarker_loading.clone(),
            landmarker_error: self.landmarker_error.clone(),
            landmarker_missing: self.landmarker_missing.clone(),
            smoothing_options: SMOOTHING
                .iter()
                .map(|value| smoothing_label(value).to_owned())
                .collect(),
            smoothing_selected: SMOOTHING
                .iter()
                .position(|value| *value == settings.tracking.filter.preset),
            blink_options: ["Very low", "Low", "Normal", "High", "Very high"]
                .iter()
                .map(|label| label.to_string())
                .collect(),
            blink_selected: BLINK_THRESHOLDS
                .iter()
                .position(|value| (*value - settings.tracking.eye_close_raw).abs() < 0.001),
            preset_options: PRESETS.iter().map(|label| label.to_string()).collect(),
            preset_selected: self.preset_position(),
            switches: AppSwitchState {
                blink: settings.effects.auto_blink != "off",
                breath: settings.effects.auto_breath != "off",
                show_fps: settings.renderer.show_fps,
                low_fps_warning: settings.renderer.low_fps_warning,
            },
            low_fps_threshold: settings.renderer.low_fps_threshold.to_string(),
            texture_options: TEXTURE_PRESETS
                .iter()
                .map(|(_, label)| label.to_string())
                .collect(),
            texture_selected: TEXTURE_PRESETS
                .iter()
                .position(|(size, _)| *size == settings.gpu.max_texture_dim),
            debug: settings.debug,
            settings_path: settings_path()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            assets_root: self
                .asset_root
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            reset_confirming: self.ui.reset_confirming,
        }
    }

    fn preset_position(&self) -> Option<usize> {
        let p = &self.settings.settings.performance;
        let values = [
            (8, 20, 12, 15, 1024),
            (10, 30, 30, 30, 2048),
            (15, 45, 45, 30, 2048),
        ];
        values.iter().position(|v| {
            v == &(
                p.tracking_fps,
                p.render_fps,
                p.idle_render_fps,
                p.preview_fps,
                self.settings.settings.gpu.max_texture_dim,
            )
        })
    }

    /// Snapshot of the tracking backend switcher for the App settings tab.
    pub(super) fn runtime_info(
        &self,
        status: &crate::ort::service::Status,
    ) -> crate::ui::RuntimeInfo {
        let options = self.runtime.options();
        let active_label = match &status.state {
            State::Running { provider, .. } => Some(provider.clone()),
            _ => None,
        };
        let lock_reason = match self.runtime.setting_override() {
            Some(value) => format!("gpu.landmarker={value} overrides the runtime"),
            None => String::new(),
        };
        crate::ui::RuntimeInfo {
            options: options.iter().map(|option| option.label.clone()).collect(),
            selected: self.runtime.selected_position(),
            active_label,
            lock_reason,
            fallback_reason: self.runtime.fallback_reason(),
        }
    }

    pub(super) fn apply_binding(&mut self, binding: &Keybind) {
        let effect = binding_effect(
            &self.settings.keybinds,
            binding,
            self.active_model.as_deref(),
        );
        if apply_effect(&mut self.active_expressions, effect) {
            self.sync_scene_expressions();
        }
    }

    fn sync_scene_expressions(&mut self) {
        let files = self.active_expressions.clone();
        if let Some(main) = self.main_id
            && let Some(state) = self.windows.get_mut(&main)
            && let Content::Model {
                scene: Some(scene), ..
            } = &mut state.content
        {
            scene.set_expressions(&files);
        }
    }

    fn open_preview(&mut self) {
        if matches!(self.camera.status().state, State::Running { .. }) {
            let camera = &self.settings.settings.camera;
            let _ = self.proxy.send_event(UserEvent::OpenWindow {
                title: "Camera".into(),
                size: requested_preview_size(camera.preview_width),
                position: camera.preview_x.zip(camera.preview_y),
                kind: WindowKind::Camera,
                reply: mpsc::channel().0,
            });
        }
    }

    fn close_preview(&mut self) {
        if let Some(id) = self
            .windows
            .iter()
            .find(|(_, state)| matches!(state.content, Content::Camera { .. }))
            .map(|(id, _)| *id)
        {
            let _ = self.proxy.send_event(UserEvent::CloseWindow(id));
        }
    }

    fn selected_index(&self) -> Option<u32> {
        self.hub
            .devices
            .lock()
            .ok()
            .and_then(|devices| selected_device_index(&devices, self.ui.selected_device))
    }

    fn start_request(&self, index: u32) -> crate::ort::source::StartRequest {
        let camera = &self.settings.settings.camera;
        crate::ort::source::StartRequest {
            index,
            width: camera.width,
            height: camera.height,
            fps: camera.fps,
            format: camera.format.clone(),
        }
    }

    /// UI-driven start: remember the device, but never auto-open the preview.
    fn start_camera(&mut self, index: u32) {
        self.pending_save_on_run = true;
        self.saved_camera_missing = false;
        self.settings.settings.camera.on = true;
        self.settings.persist();
        let request = self.start_request(index);
        let _ = self.camera.start(request);
    }

    fn stop_camera(&mut self) {
        let _ = self.camera.stop();
        self.pending_save_on_run = false;
        self.settings.settings.camera.on = false;
        self.settings.persist();
    }

    fn character_folder(root: &Path) -> PathBuf {
        root.join("character")
    }

    fn open_path(path: &Path) {
        #[cfg(windows)]
        let result = std::process::Command::new("explorer.exe").arg(path).spawn();
        #[cfg(target_os = "macos")]
        let result = std::process::Command::new("open").arg(path).spawn();
        #[cfg(not(any(windows, target_os = "macos")))]
        let result = std::process::Command::new("xdg-open").arg(path).spawn();
        if let Err(error) = result {
            diag!("cannot open {}: {error}", path.display());
        }
    }

    /// Open the containing folder with the item selected where the platform
    /// supports it.
    fn open_file_location(path: &Path) {
        #[cfg(windows)]
        let result = std::process::Command::new("explorer.exe")
            .arg(explorer_select_argument(path))
            .spawn();
        #[cfg(target_os = "macos")]
        let result = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
        #[cfg(not(any(windows, target_os = "macos")))]
        let result = std::process::Command::new("xdg-open")
            .arg(path.parent().unwrap_or(path))
            .spawn();
        if let Err(error) = result {
            diag!("cannot open {}: {error}", path.display());
        }
    }

    /// Apply the actions the UI produced this frame.
    pub(super) fn apply(&mut self, actions: Vec<UiAction>) {
        for action in actions {
            match action {
                UiAction::ToggleSettings => self.ui.settings_open = !self.ui.settings_open,
                UiAction::SelectTab(tab) => {
                    if self.ui.tab != tab && tab == crate::ui::Tab::Model {
                        self.refresh_models();
                    }
                    self.ui.tab = tab;
                }
                UiAction::Rescan => self.enumerate_devices(),
                UiAction::StartCamera => {
                    if let Some(index) = self.selected_index() {
                        self.start_camera(index);
                    }
                }
                UiAction::StopCamera => self.stop_camera(),
                UiAction::SelectDevice(position) => {
                    let Some((index, name)) = self.hub.devices.lock().ok().and_then(|devices| {
                        selected_device_index(&devices, Some(position))
                            .map(|index| (index, devices.name_of(index)))
                    }) else {
                        continue;
                    };
                    self.ui.selected_device = Some(position);
                    self.probe_modes(index);
                    self.settings.set_last_camera(
                        LastCamera {
                            index: Some(index),
                            name,
                        },
                        self.settings.settings.camera.on,
                    );
                    // Picking a different device while running applies it live.
                    if matches!(self.camera.status().state, State::Running { .. }) {
                        self.start_camera(index);
                    }
                }
                UiAction::SelectMode(position) => {
                    let Some(mode) = self.camera_modes.get(position).cloned() else {
                        continue;
                    };
                    if let Some(devices) = self.hub.devices.lock().ok().as_mut() {
                        devices.selected_mode = Some(position);
                    }
                    self.settings.settings.camera.width = mode.width;
                    self.settings.settings.camera.height = mode.height;
                    self.settings.settings.camera.fps = mode.fps;
                    self.settings.settings.camera.format = mode.format;
                    self.settings.persist();
                    if matches!(self.camera.status().state, State::Running { .. })
                        && let Some(index) = self.mode_device.or_else(|| self.selected_index())
                    {
                        self.start_camera(index);
                    }
                }
                UiAction::SetAutoStart(on) => {
                    self.settings.settings.camera.on = on;
                    self.settings.persist();
                }
                UiAction::TogglePreview => {
                    let open = self
                        .windows
                        .values()
                        .any(|state| matches!(state.content, Content::Camera { .. }));
                    if open {
                        self.close_preview();
                    } else if matches!(self.camera.status().state, State::Running { .. }) {
                        self.ui.preview_warning = true;
                        self.main_window().request_redraw();
                    }
                }
                UiAction::ConfirmPreviewWarning => {
                    self.ui.preview_warning = false;
                    self.open_preview();
                }
                UiAction::ClosePreviewWarning => {
                    self.ui.preview_warning = false;
                    self.main_window().request_redraw();
                }
                UiAction::SelectModel(position) => {
                    self.ui.selected_model = Some(position);
                    self.ui.capturing_expression = None;
                    self.model_load_error = None;
                }
                UiAction::RenderModel(position) => {
                    let Some(entry) = self.model_entries.get(position).cloned() else {
                        continue;
                    };
                    self.ui.selected_model = Some(position);
                    self.model_loading = Some(entry.id.clone());
                    self.model_load_error = None;
                    let _ = self.proxy.send_event(UserEvent::SwapModel {
                        id: entry.id,
                        path: entry.path,
                    });
                }
                UiAction::UnloadModel => {
                    if let Some(main) = self.main_id
                        && let Some(state) = self.windows.get_mut(&main)
                        && let Content::Model { scene, .. } = &mut state.content
                    {
                        *scene = None;
                    }
                    self.note_active_model(None, None);
                }
                UiAction::ShowModelFolder => {
                    if let Some(root) = self.asset_root.clone() {
                        Self::open_path(&Self::character_folder(&root));
                    }
                }
                UiAction::CaptureExpression(position, display) => {
                    if display.is_empty() {
                        self.ui.capturing_expression = Some(position);
                        continue;
                    }
                    let Some(binding) = Keybind::parse(&display) else {
                        continue;
                    };
                    let Some((model, file)) = self.expression_row(position) else {
                        continue;
                    };
                    match self.settings.keybinds.set(
                        &model,
                        &file,
                        &binding,
                        &self.expression_defaults,
                    ) {
                        Ok(()) => {
                            self.settings.persist();
                            self.ui.capturing_expression = None;
                            self.ui.key_conflict.clear();
                            self.pending_conflict = None;
                        }
                        Err((owner_model, owner_file)) => {
                            self.ui.capturing_expression = None;
                            self.ui.key_conflict = format!(
                                "{display} is already used by {owner_model} · {owner_file}."
                            );
                            self.pending_conflict = Some((position, display, binding));
                        }
                    }
                }
                UiAction::ReplaceConflict => {
                    let Some((position, _, binding)) = self.pending_conflict.take() else {
                        continue;
                    };
                    let Some((model, file)) = self.expression_row(position) else {
                        continue;
                    };
                    // Unbind every other row, including sidecar defaults, so
                    // the key can move to this expression.
                    let owners = self.settings.keybinds.conflicts(&model, &file, &binding);
                    for (owner_model, owner_file) in owners {
                        let _ = self.settings.keybinds.set(
                            &owner_model,
                            &owner_file,
                            &Keybind::default(),
                            &self.expression_defaults,
                        );
                    }
                    let _ = self.settings.keybinds.set(
                        &model,
                        &file,
                        &binding,
                        &self.expression_defaults,
                    );
                    self.ui.key_conflict.clear();
                    self.settings.persist();
                }
                UiAction::CaptureClearAll(display) => {
                    if display.is_empty() {
                        self.ui.capturing_clear_all = true;
                        continue;
                    }
                    let Some(binding) = Keybind::parse(&display) else {
                        continue;
                    };
                    match self.settings.keybinds.set_clear_all(&binding) {
                        Ok(()) => {
                            self.ui.capturing_clear_all = false;
                            self.ui.clear_all_error.clear();
                            self.settings.persist();
                        }
                        Err(reason) => {
                            self.ui.capturing_clear_all = false;
                            self.ui.clear_all_error = reason;
                        }
                    }
                }
                UiAction::CancelCapture => {
                    self.ui.capturing_expression = None;
                    self.ui.capturing_clear_all = false;
                    self.pending_conflict = None;
                    self.ui.key_conflict.clear();
                    self.ui.clear_all_error.clear();
                }
                UiAction::SetExpressionSearch(search) => self.ui.expression_search = search,
                UiAction::TryExpression(position) => {
                    let Some((_, file)) = self.expression_row(position) else {
                        continue;
                    };
                    toggle_expression(&mut self.active_expressions, &file);
                    self.sync_scene_expressions();
                }
                UiAction::ClearExpressions => {
                    self.active_expressions.clear();
                    self.sync_scene_expressions();
                }
                UiAction::SetRunOn(position) => {
                    let Some(value) = self
                        .runtime
                        .options()
                        .get(position)
                        .map(|option| option.value.clone())
                    else {
                        continue;
                    };
                    match self.runtime.select(&value) {
                        Ok(()) => {
                            self.settings.settings.gpu.landmarker = value;
                            self.settings.persist();
                            // The service reads the shared choice on Start; reopen
                            // it now so a change applies without a manual stop.
                            if let State::Running { device, .. } = self.camera.status().state {
                                self.start_camera(device.index);
                            }
                            if self.ui.settings_open {
                                self.main_window().request_redraw();
                            }
                        }
                        Err(reason) => diag!("runtime: {reason}"),
                    }
                }
                UiAction::SetLandmarker(position) => {
                    let Some(entry) = self.landmarkers.get(position).cloned() else {
                        continue;
                    };
                    let previous = self.model_slot.lock().unwrap().clone();
                    self.landmarker_loading = Some(entry.id.clone());
                    self.landmarker_error = None;
                    self.landmarker_missing = None;
                    self.main_window().request_redraw();
                    let slot = self.model_slot.clone();
                    let camera = self.camera.clone();
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let result =
                            crate::ort::discovery::verify_selected(&entry.path).map(|files| {
                                crate::ort::discovery::LandmarkerChoice {
                                    id: entry.id.clone(),
                                    files,
                                }
                            });
                        match result {
                            Ok(choice) => {
                                *slot.lock().unwrap() = Some(choice);
                                let outcome = camera
                                    .reload()
                                    .recv_timeout(std::time::Duration::from_secs(30))
                                    .unwrap_or_else(|_| Err("model load timed out".into()));
                                if outcome.is_err() {
                                    *slot.lock().unwrap() = previous;
                                }
                                let _ = proxy.send_event(UserEvent::LandmarkerLoaded {
                                    id: entry.id.clone(),
                                    result: outcome,
                                });
                            }
                            Err(error) => {
                                let _ = proxy.send_event(UserEvent::LandmarkerLoaded {
                                    id: entry.id.clone(),
                                    result: Err(error),
                                });
                            }
                        }
                    });
                }
                UiAction::RescanModels => {
                    self.refresh_models();
                    self.landmarker_error = None;
                    self.landmarker_missing = None;
                    self.main_window().request_redraw();
                }
                UiAction::SetSmoothing(position) => {
                    let Some(preset) = SMOOTHING.get(position) else {
                        continue;
                    };
                    self.settings.settings.tracking.filter.preset = (*preset).to_owned();
                    self.settings.persist();
                }
                UiAction::SetBlinkSensitivity(position) => {
                    let Some(value) = BLINK_THRESHOLDS.get(position) else {
                        continue;
                    };
                    self.settings.settings.tracking.eye_close_raw = *value;
                    self.settings.persist();
                }
                UiAction::Recenter => {
                    let running = matches!(self.camera.status().state, State::Running { .. });
                    let index = match &self.camera.status().state {
                        State::Running { device, .. } => Some(device.index),
                        _ => self.selected_index(),
                    };
                    if let Some(index) = index {
                        if running {
                            let _ = self.camera.stop();
                        }
                        self.start_camera(index);
                    }
                }
                UiAction::SetPreset(position) => {
                    let values = [
                        (8, 20, 12, 15, 1024, 24),
                        (10, 30, 30, 30, 2048, 24),
                        (15, 45, 45, 30, 2048, 24),
                    ];
                    let Some((tracking, render, idle, preview, texture, threshold)) =
                        values.get(position)
                    else {
                        continue;
                    };
                    let settings = &mut self.settings.settings;
                    settings.performance.tracking_fps = *tracking;
                    settings.performance.render_fps = *render;
                    settings.performance.idle_render_fps = *idle;
                    settings.performance.preview_fps = *preview;
                    settings.gpu.max_texture_dim = *texture;
                    settings.renderer.low_fps_threshold = *threshold;
                    self.max_texture_dim = *texture;
                    self.settings.persist();
                    self.main_window().request_redraw();
                }
                UiAction::ToggleSwitch(switch) => {
                    let settings = &mut self.settings.settings;
                    match switch {
                        AppSwitch::Blink => {
                            settings.effects.auto_blink = if settings.effects.auto_blink == "off" {
                                "auto".into()
                            } else {
                                "off".into()
                            };
                        }
                        AppSwitch::Breath => {
                            settings.effects.auto_breath = if settings.effects.auto_breath == "off"
                            {
                                "auto".into()
                            } else {
                                "off".into()
                            };
                        }
                        AppSwitch::ShowFps => {
                            settings.renderer.show_fps = !settings.renderer.show_fps
                        }
                        AppSwitch::LowFpsWarning => {
                            settings.renderer.low_fps_warning = !settings.renderer.low_fps_warning
                        }
                    }
                    self.settings.persist();
                    self.main_window().request_redraw();
                }
                UiAction::SetDebug(value) => {
                    self.settings.settings.debug = value;
                    self.settings.persist();
                }
                UiAction::SetTextureSize(position) => {
                    let Some((size, _)) = TEXTURE_PRESETS.get(position) else {
                        continue;
                    };
                    self.settings.settings.gpu.max_texture_dim = *size;
                    self.settings.persist();
                }
                UiAction::SetNumber(key, value) => {
                    let Ok(number) = value.trim().parse::<u32>() else {
                        continue;
                    };
                    if key == "low_fps_threshold" {
                        self.settings.settings.renderer.low_fps_threshold = number;
                        self.settings.persist();
                    }
                }
                UiAction::OpenSettingsFile => {
                    if let Some(path) = settings_path() {
                        Self::open_file_location(&path);
                    }
                }
                UiAction::OpenAssetsFolder => {
                    if let Some(root) = self.asset_root.clone() {
                        Self::open_file_location(&root);
                    }
                }
                UiAction::ChooseBackground => {
                    self.ui.background_message.clear();
                    let picked = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "jpeg", "jpg"])
                        .add_filter("Video", &["mp4"])
                        .pick_file();
                    if let Some(path) = picked {
                        let ext = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        match ext.as_str() {
                            "png" | "jpeg" | "jpg" | "mp4" => {
                                let path_str = path.display().to_string();
                                self.settings.settings.background.path = path_str.clone();
                                self.settings.persist();
                                if let Some(main) = self.main_id
                                    && let Some(state) = self.windows.get_mut(&main)
                                    && let Content::Model {
                                        scene: Some(scene), ..
                                    } = &mut state.content
                                {
                                    scene.set_background(&self.ctx, &path_str);
                                }
                            }
                            _ => {
                                self.ui.background_message =
                                    "Unsupported file type. Choose png, jpeg, jpg, or mp4.".into();
                            }
                        }
                    }
                }
                UiAction::ClearBackground => {
                    self.settings.settings.background.path.clear();
                    self.settings.persist();
                    self.ui.background_message.clear();
                    if let Some(main) = self.main_id
                        && let Some(state) = self.windows.get_mut(&main)
                        && let Content::Model {
                            scene: Some(scene), ..
                        } = &mut state.content
                    {
                        scene.clear_background();
                    }
                }
                UiAction::ResetView => {
                    self.view_zoom = 1.0;
                    self.view_pan = (0.0, 0.0);
                    self.settings.settings.view.zoom = 1.0;
                    self.settings.settings.view.pan_x = 0.0;
                    self.settings.settings.view.pan_y = 0.0;
                    self.settings.persist();
                    if let Some(main) = self.main_id
                        && let Some(state) = self.windows.get_mut(&main)
                        && let Content::Model {
                            scene: Some(scene), ..
                        } = &mut state.content
                    {
                        scene.set_view(1.0, (0.0, 0.0));
                    }
                }
                UiAction::ArmReset => self.ui.reset_confirming = true,
                UiAction::CancelReset => self.ui.reset_confirming = false,
                UiAction::ResetSettings => {
                    if let Some(path) = settings_path() {
                        if let Err(error) = crate::settings::factory_reset(&path) {
                            diag!("settings: reset failed: {error}");
                        }
                    }
                    self.settings.settings = Settings::default();
                    self.settings.session = SessionFile::default();
                    self.settings.keybinds = crate::settings::KeybindStore::default();
                    self.settings.persist();
                    self.ui.selected_model = None;
                    self.ui.reset_confirming = false;
                    self.ui.expression_search.clear();
                    self.model_loading = None;
                    self.model_load_error = None;
                    self.main_window().request_redraw();
                }
            }
        }
    }

    fn expression_row(&self, position: usize) -> Option<(String, String)> {
        let model = self.active_model.clone()?;
        let (_, file) = self.expression_rows.get(position)?;
        Some((model, file.clone()))
    }
}

#[derive(Debug, PartialEq, Eq)]
enum BindingEffect {
    Ignore,
    ClearExpressions,
    Toggle(String),
}

/// The clear key always wins, so it can never toggle a bound expression.
fn binding_effect(
    keybinds: &KeybindStore,
    binding: &Keybind,
    active_model: Option<&str>,
) -> BindingEffect {
    if binding.key.is_empty() {
        return BindingEffect::Ignore;
    }
    if binding == keybinds.clear_all() {
        return BindingEffect::ClearExpressions;
    }
    let Some((model, file)) = keybinds.owner(binding) else {
        return BindingEffect::Ignore;
    };
    if active_model != Some(model.as_str()) {
        return BindingEffect::Ignore;
    }
    BindingEffect::Toggle(file)
}

/// Apply a resolved binding to the active list; true when something changed.
fn apply_effect(active: &mut Vec<String>, effect: BindingEffect) -> bool {
    match effect {
        BindingEffect::Ignore => false,
        BindingEffect::ClearExpressions => {
            if active.is_empty() {
                return false;
            }
            active.clear();
            true
        }
        BindingEffect::Toggle(file) => {
            toggle_expression(active, &file);
            true
        }
    }
}

/// Camera previews never open below 320x180 and always keep 16:9.
fn requested_preview_size(width: u32) -> (u32, u32) {
    let width = width.max(320);
    (width, width * 9 / 16)
}

#[cfg(windows)]
fn explorer_select_argument(path: &Path) -> std::ffi::OsString {
    let mut argument = std::ffi::OsString::from("/select,");
    argument.push(path.as_os_str());
    argument
}

fn smoothing_label(value: &str) -> &'static str {
    match value {
        "off" => "Off",
        "low" => "Low",
        "medium" => "Medium",
        _ => "High",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egui_drives_global_keys_only_outside_windows() {
        assert!(egui_binding(&Keybind::parse("1").unwrap()));
        assert_eq!(
            egui_binding(&Keybind::parse("F9").unwrap()),
            cfg!(not(windows))
        );
    }

    #[test]
    fn model_folder_opens_the_character_directory() {
        assert_eq!(
            WindowManager::character_folder(Path::new("assets")),
            PathBuf::from("assets/character")
        );
    }

    #[test]
    fn texture_presets_cover_low_to_maximum() {
        assert_eq!(
            TEXTURE_PRESETS.map(|(size, _)| size),
            [1024, 2048, 4096, 8192]
        );
        assert!(TEXTURE_PRESETS[0].1.starts_with("Low"));
        assert!(TEXTURE_PRESETS[3].1.starts_with("Maximum"));
    }

    #[test]
    fn camera_preview_opens_sixteen_by_nine_and_never_below_the_minimum() {
        assert_eq!(requested_preview_size(480), (480, 270));
        assert_eq!(requested_preview_size(1280), (1280, 720));
        assert_eq!(requested_preview_size(120), (320, 180));
    }

    #[test]
    fn clear_key_clears_expressions_and_a_new_key_replaces_it() {
        let f9 = Keybind::parse("F9").unwrap();
        let f10 = Keybind::parse("F10").unwrap();
        let mut defaults = std::collections::BTreeMap::new();
        defaults.insert(
            crate::settings::key_id("NaraXZ", "smile.exp.json"),
            f9.clone(),
        );
        let mut store = KeybindStore::load(std::collections::BTreeMap::new(), Some("F9".into()));
        store.rebuild_owners_with(&defaults);

        // The clear key wins over the expression sharing it and empties the
        // active list, leaving the model on its default state.
        let mut active = vec!["smile.exp.json".to_owned()];
        let effect = binding_effect(&store, &f9, Some("NaraXZ"));
        assert_eq!(effect, BindingEffect::ClearExpressions);
        assert!(apply_effect(&mut active, effect));
        assert!(active.is_empty());

        // After rebinding, the old key only toggles its expression and never
        // resets the list.
        store.set_clear_all(&f10).unwrap();
        let effect = binding_effect(&store, &f9, Some("NaraXZ"));
        assert_eq!(effect, BindingEffect::Toggle("smile.exp.json".into()));
        let mut active = Vec::new();
        assert!(apply_effect(&mut active, effect));
        assert_eq!(active, ["smile.exp.json"]);
        assert_eq!(
            binding_effect(&store, &f10, Some("NaraXZ")),
            BindingEffect::ClearExpressions
        );
    }

    #[test]
    #[cfg(windows)]
    fn explorer_selects_the_exact_file() {
        assert_eq!(
            explorer_select_argument(Path::new(r"C:\Argon\settings.toml")),
            std::ffi::OsString::from(r"/select,C:\Argon\settings.toml")
        );
    }
}
