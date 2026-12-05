/// Which tab is open in the settings popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Camera,
    Model,
    ModelSettings,
    AppSettings,
}

impl Tab {
    pub(super) const ALL: [Tab; 4] = [
        Tab::Camera,
        Tab::Model,
        Tab::ModelSettings,
        Tab::AppSettings,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Tab::Camera => "Camera",
            Tab::Model => "Model",
            Tab::ModelSettings => "Model settings",
            Tab::AppSettings => "App settings",
        }
    }
}

/// Small, owned UI state. Status and devices are passed in, never copied here.
#[derive(Debug, Default, Clone)]
pub struct UiState {
    pub settings_open: bool,
    pub tab: Tab,
    /// Index into the current device list chosen in the dropdown.
    pub selected_device: Option<usize>,
    /// Compatibility signal from the window lane; the UI does not retain camera paths.
    pub saved_camera_missing: bool,
    pub selected_model: Option<usize>,
    pub capturing_expression: Option<usize>,
    pub capturing_clear_all: bool,
    pub expression_search: String,
    pub key_conflict: String,
    pub clear_all_error: String,
    pub reset_confirming: bool,
    pub preview_warning: bool,
    pub background_path: String,
    pub background_missing: bool,
    pub background_message: String,
}

/// What the UI wants the window manager to do this frame.
#[derive(Debug, Clone, PartialEq)]
pub enum UiAction {
    ToggleSettings,
    SelectTab(Tab),
    Rescan,
    StartCamera,
    StopCamera,
    SelectDevice(usize),
    SelectMode(usize),
    TogglePreview,
    ConfirmPreviewWarning,
    ClosePreviewWarning,
    SetAutoStart(bool),
    SelectModel(usize),
    RenderModel(usize),
    UnloadModel,
    ShowModelFolder,
    CaptureExpression(usize, String),
    CaptureClearAll(String),
    CancelCapture,
    ReplaceConflict,
    TryExpression(usize),
    ClearExpressions,
    SetExpressionSearch(String),
    SetMouthShape(String),
    SetRunOn(usize),
    SetLandmarker(usize),
    RescanModels,
    SetSmoothing(usize),
    SetBlinkSensitivity(usize),
    Recenter,
    SetPreset(usize),
    SetTextureSize(usize),
    ToggleSwitch(AppSwitch),
    SetDebug(bool),
    SetNumber(&'static str, String),
    OpenSettingsFile,
    OpenAssetsFolder,
    ArmReset,
    CancelReset,
    ResetSettings,
    ChooseBackground,
    ClearBackground,
    ResetView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppSwitch {
    Blink,
    ShowFps,
    LowFpsWarning,
}

/// A cheap snapshot of what the Camera tab needs. Cloned once per frame by the
/// window manager; the UI holds no locks while drawing.
#[derive(Debug, Clone, Default)]
pub struct DeviceList {
    pub items: Vec<String>,
    /// The `DeviceInfo::index` for each entry of `items`, parallel by position.
    pub indexes: Vec<u32>,
    pub scanning: bool,
    pub preview_open: bool,
    pub on: bool,
    /// Real modes reported by the camera owner thread for the selected device.
    pub modes: Vec<String>,
    pub selected_mode: Option<usize>,
    pub probing_modes: bool,
    /// Measured camera fps from the running service, not the preview redraw rate.
    pub measured_fps: Option<u32>,
}

impl DeviceList {
    pub fn names(&self) -> Vec<String> {
        self.items
            .iter()
            .zip(&self.indexes)
            .map(|(name, index)| format!("{name} (index {index})"))
            .collect()
    }

    pub fn position(&self, index: u32) -> Option<usize> {
        self.indexes.iter().position(|value| *value == index)
    }

    /// The display name for a device index, used when saving the last camera.
    pub fn name_of(&self, index: u32) -> Option<String> {
        self.position(index)
            .and_then(|position| self.items.get(position).cloned())
    }
}

/// One model card in the Models tab. Paths stay in the window lane; the UI
/// receives only display strings and an optional card picture.
#[derive(Debug, Clone, Default)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    /// Card picture path discovered beside the model marker, if any.
    pub picture: Option<String>,
    pub load_error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ModelSnapshot {
    pub items: Vec<ModelInfo>,
    pub selected: Option<usize>,
    pub active: Option<String>,
    pub loading: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ExpressionRow {
    pub name: String,
    pub file: String,
    pub key: String,
    pub bound: bool,
    /// True while this expression is switched on in the current scene.
    pub active: bool,
    /// Another row already uses this key, including a sidecar default.
    pub conflict: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ExpressionSnapshot {
    pub model: String,
    pub rows: Vec<ExpressionRow>,
    pub capturing: Option<usize>,
    pub capturing_clear_all: bool,
    pub conflict: Option<String>,
    pub clear_all_key: String,
    pub clear_all_error: String,
    pub search: String,
    pub mouth_shape: String,
    pub mouth_shape_available: bool,
}

/// Snapshot of the ONNX runtime switcher. Labels and selection come from the
/// backend's real hardware inventory; while Running, `active_label` is the
/// verified provider reported by the backend, not the user's input.
#[derive(Debug, Clone, Default)]
pub struct RuntimeInfo {
    pub options: Vec<String>,
    pub selected: Option<usize>,
    pub active_label: Option<String>,
    pub lock_reason: String,
    pub fallback_reason: String,
}

/// All values the App settings tab can show or change.
#[derive(Debug, Clone, Default)]
pub struct AppSnapshot {
    pub run_on_options: Vec<String>,
    pub run_on_selected: Option<usize>,
    pub run_on_reason: String,
    pub landmarker_options: Vec<String>,
    pub landmarker_selected: Option<usize>,
    pub landmarker_loading: Option<String>,
    pub landmarker_error: Option<String>,
    pub landmarker_missing: Option<String>,
    pub smoothing_options: Vec<String>,
    pub smoothing_selected: Option<usize>,
    pub blink_options: Vec<String>,
    pub blink_selected: Option<usize>,
    pub preset_options: Vec<String>,
    pub preset_selected: Option<usize>,
    pub switches: AppSwitchState,
    pub low_fps_threshold: String,
    pub texture_options: Vec<String>,
    pub texture_selected: Option<usize>,
    pub debug: bool,
    pub settings_path: String,
    pub assets_root: String,
    pub reset_confirming: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AppSwitchState {
    pub blink: bool,
    pub show_fps: bool,
    pub low_fps_warning: bool,
}
