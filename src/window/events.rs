use std::sync::mpsc;

use winit::window::WindowId;

/// What a freshly opened window should render.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowKind {
    Camera,
}

/// Requests sent to the event loop thread, where window creation is allowed.
#[derive(Debug)]
pub enum UserEvent {
    OpenWindow {
        title: String,
        size: (u32, u32),
        position: Option<(i32, i32)>,
        kind: WindowKind,
        reply: mpsc::Sender<WindowId>,
    },
    CloseWindow(WindowId),
    CameraData,
    Devices(Result<Vec<(String, u32)>, String>),
    Modes {
        index: u32,
        result: Result<Vec<crate::ort::source::ModeInfo>, String>,
    },
    SwapModel {
        id: String,
        path: std::path::PathBuf,
    },
    LandmarkerLoaded {
        id: String,
        result: Result<(), String>,
    },
    BackgroundPicked(Option<std::path::PathBuf>),
}
