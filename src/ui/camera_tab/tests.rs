use super::*;
use crate::ort::source::{DeviceInfo, Format, PixelFormat};
use crate::ui::RuntimeInfo;

fn status(state: State) -> Status {
    Status {
        generation: 1,
        state,
        not_responding: false,
    }
}

fn devices() -> DeviceList {
    DeviceList {
        items: vec!["Alpha".into(), "Beta".into()],
        indexes: vec![2, 9],
        ..Default::default()
    }
}

fn running() -> State {
    State::Running {
        device: DeviceInfo {
            index: 9,
            name: "Beta".into(),
            description: String::new(),
        },
        format: Format {
            width: 640,
            height: 480,
            pixels: PixelFormat::Rgba8,
            capture_format: "RGBA".into(),
        },
        measured_fps: Some(30.0),
        provider: "cpu".into(),
    }
}

#[test]
fn camera_info_uses_the_running_device_and_measured_delivery() {
    let lines = info_lines(&status(running()), &devices(), None);
    assert!(lines[0].contains("Beta"), "device line: {}", lines[0]);
    assert_eq!(lines[1], "State: Running");
    assert!(
        lines[2].contains("640×480") && lines[2].contains("30 FPS"),
        "delivery line: {}",
        lines[2]
    );
}

#[test]
fn stopped_camera_info_names_the_selected_device() {
    let lines = info_lines(&status(State::Stopped), &devices(), Some(1));
    assert!(
        lines[0].contains("Beta (index 9)"),
        "device line: {}",
        lines[0]
    );
    assert_eq!(lines[1], "State: Stopped");
    assert_eq!(lines[2], "Delivery: —");
}

#[test]
fn start_stop_follows_the_real_service_state() {
    assert_eq!(
        start_stop_button(&State::Stopped),
        ("Start camera", Some(UiAction::StartCamera))
    );
    assert_eq!(
        start_stop_button(&running()),
        ("Stop camera", Some(UiAction::StopCamera))
    );
    assert_eq!(start_stop_button(&State::Starting).1, None);

    assert!(start_stop_enabled(&State::Stopped, false, Some(0), false));
    assert!(!start_stop_enabled(&State::Stopped, false, None, false));
    assert!(start_stop_enabled(&running(), false, None, false));
    assert!(!start_stop_enabled(&running(), true, None, false));
}

#[test]
fn mode_dropdown_uses_the_real_supported_formats() {
    let (state, status, mut devices) = crate::ui::tests_support::frame();
    devices.modes = vec!["640×480 · 30 FPS".into()];
    devices.selected_mode = Some(0);
    let text = crate::ui::tests_support::draw_body(
        &state,
        &status,
        &devices,
        &RuntimeInfo::default(),
        800.0,
    );
    assert!(text.contains("Mode"), "{text}");
    assert!(text.contains("640×480 · 30 FPS"), "{text}");
}

#[test]
fn frame_shows_the_camera_readout_and_auto_start_checkbox() {
    let (state, status, devices) = crate::ui::tests_support::frame();
    let runtime = RuntimeInfo::default();
    let text = crate::ui::tests_support::draw_body(&state, &status, &devices, &runtime, 800.0);
    for expected in [
        "Device: USB Camera (index 0)",
        "State: Stopped",
        "Delivery: —",
        "Start camera",
        "Rescan",
        "Preview",
        "Start camera automatically when Argon opens",
    ] {
        assert!(
            text.contains(expected),
            "label {expected:?} missing: {text}"
        );
    }
    for gone in ["Tracking", "ONNX runtime", "CPU"] {
        assert!(
            !text.contains(gone),
            "removed element {gone:?} still drawn: {text}"
        );
    }
}

#[test]
fn rescan_is_disabled_while_busy_or_scanning() {
    assert!(rescan_enabled(false, false));
    assert!(!rescan_enabled(true, false));
    assert!(!rescan_enabled(false, true));
}

#[test]
fn error_line_is_visible_only_while_an_error_exists() {
    assert!(error_line(&status(State::Stopped)).is_none());
    assert!(error_line(&status(running())).is_none());
    let failed = status(State::Failed {
        kind: FailureKind::DeviceLost,
        message: "gone".into(),
    });
    let (message, failed_flag, warn) = error_line(&failed).unwrap();
    assert!(message.contains("disconnected") && failed_flag && !warn);
    let mut not_responding = status(State::Stopped);
    not_responding.not_responding = true;
    let (_, failed_flag, warn) = error_line(&not_responding).unwrap();
    assert!(!failed_flag && warn);
}

#[test]
fn no_saved_camera_path_or_stale_position_is_used() {
    let state = UiState {
        selected_device: Some(4),
        saved_camera_missing: true,
        ..Default::default()
    };
    let stopped = status(State::Stopped);
    let devices = devices();
    assert_eq!(selected_position(&state, &stopped, &devices), None);

    let mut state = state;
    state.selected_device = None;
    assert_eq!(
        selected_position(&state, &status(running()), &devices),
        Some(1)
    );
}

#[test]
fn status_pill_and_unbuilt_placeholders_are_absent_from_the_frame() {
    let (state, status, devices) = crate::ui::tests_support::frame();
    let runtime = RuntimeInfo::default();
    let text = crate::ui::tests_support::draw_body(&state, &status, &devices, &runtime, 800.0);
    for gone in [
        "Error",
        "✕",
        "Available when tracking",
        "Supported modes appear",
    ] {
        assert!(
            !text.contains(gone),
            "removed element {gone:?} still drawn: {text}"
        );
    }
}
