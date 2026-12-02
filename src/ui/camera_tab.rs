//! The Camera tab: reads a status snapshot and a device list, then emits
//! actions. Never touches the service directly.

use egui::{RichText, Ui};

use super::theme;
use super::widgets::{card_body, dropdown, status_line};
use super::{DeviceList, UiAction, UiState};
use crate::ort::service::{FailureKind, State, Status};

pub fn show(ui: &mut Ui, state: &UiState, status: &Status, devices: &DeviceList) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let busy = matches!(status.state, State::Starting | State::Stopping);
    let selected = selected_position(state, status, devices);

    card_body(ui, |ui| {
        ui.horizontal(|ui| {
            if let Some(position) = dropdown(
                ui,
                "camera-device",
                "Select a camera…",
                &devices.names(),
                selected,
            ) {
                actions.push(UiAction::SelectDevice(position));
            }
            let rescan =
                egui::Button::new("↻  Rescan").min_size(egui::vec2(0.0, theme::BUTTON_MIN_HEIGHT));
            if ui
                .add_enabled(rescan_enabled(busy, devices.scanning), rescan)
                .clicked()
            {
                actions.push(UiAction::Rescan);
            }
        });
        if devices.scanning {
            ui.label(RichText::new("Scanning…").small().color(theme::text_weak()));
        }

        ui.add_space(theme::SPACE_SMALL);
        for line in info_lines(status, devices, selected) {
            ui.label(RichText::new(line).small());
        }

        ui.add_space(theme::SPACE_SMALL);
        let (label, action) = start_stop_button(&status.state);
        let enabled =
            start_stop_enabled(&status.state, busy, selected, devices.scanning) && action.is_some();
        let text = if enabled {
            RichText::new(label).color(theme::TEXT_ON_ACCENT)
        } else {
            RichText::new(label).color(theme::text_weak())
        };
        if ui
            .add_enabled(
                enabled,
                egui::Button::new(text)
                    .fill(theme::ACCENT)
                    .min_size(egui::vec2(ui.available_width(), theme::BUTTON_MIN_HEIGHT)),
            )
            .clicked()
            && let Some(action) = action
        {
            actions.push(action);
        }

        let mut preview = devices.preview_open;
        if ui
            .add_enabled(
                devices.preview_open || matches!(status.state, State::Running { .. }),
                egui::Checkbox::new(&mut preview, "Preview"),
            )
            .clicked()
        {
            actions.push(UiAction::TogglePreview);
        }

        let mut auto_start = devices.on;
        if ui
            .checkbox(
                &mut auto_start,
                "Start camera automatically when Argon opens",
            )
            .clicked()
        {
            actions.push(UiAction::SetAutoStart(auto_start));
        }

        ui.add_space(theme::SPACE_SMALL);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Mode").small().color(theme::text_weak()));
            if devices.modes.is_empty() {
                ui.add_enabled(
                    false,
                    egui::Button::new("—").min_size(egui::vec2(92.0, theme::BUTTON_MIN_HEIGHT)),
                );
            } else {
                let mode = devices
                    .selected_mode
                    .or_else(|| (!devices.modes.is_empty()).then_some(0));
                if let Some(position) =
                    dropdown(ui, "camera-mode", "Select a mode…", &devices.modes, mode)
                {
                    actions.push(UiAction::SelectMode(position));
                }
            }
        });
        if devices.probing_modes {
            ui.label(
                RichText::new("Reading modes…")
                    .small()
                    .color(theme::text_weak()),
            );
        }
        if let Some((message, failed, warn)) = error_line(status) {
            status_line(ui, &message, failed, warn);
        }
    });

    actions
}

fn info_lines(status: &Status, devices: &DeviceList, selected: Option<usize>) -> Vec<String> {
    vec![
        format!("Device: {}", device_line(status, devices, selected)),
        format!("State: {}", state_line(status)),
        format!("Delivery: {}", delivery_line(status)),
    ]
}

fn device_line(status: &Status, devices: &DeviceList, selected: Option<usize>) -> String {
    match &status.state {
        State::Running { device, .. } if !device.name.is_empty() => device.name.clone(),
        State::Running { device, .. } => format!("Camera {}", device.index),
        _ => selected
            .and_then(|position| devices.names().get(position).cloned())
            .unwrap_or_else(|| "No camera selected".into()),
    }
}

fn state_line(status: &Status) -> &'static str {
    match &status.state {
        State::Stopped => "Stopped",
        State::Starting => "Starting…",
        State::Running { .. } => "Running",
        State::Stopping => "Stopping…",
        State::Failed { .. } => "Failed",
    }
}

fn delivery_line(status: &Status) -> String {
    match &status.state {
        State::Running {
            format,
            measured_fps,
            ..
        } => {
            let fps = measured_fps
                .map(|value| format!(" · {} FPS", value.round() as u32))
                .unwrap_or_default();
            format!("{}×{}{fps}", format.width, format.height)
        }
        _ => "—".into(),
    }
}

fn rescan_enabled(busy: bool, scanning: bool) -> bool {
    !busy && !scanning
}

fn selected_position(state: &UiState, status: &Status, devices: &DeviceList) -> Option<usize> {
    state
        .selected_device
        .filter(|position| *position < devices.items.len().min(devices.indexes.len()))
        .or_else(|| match &status.state {
            State::Running { device, .. } => devices.position(device.index),
            _ => None,
        })
}

/// The Start/Stop label and action follow only the real service state.
fn start_stop_button(state: &State) -> (&'static str, Option<UiAction>) {
    match state {
        State::Stopped | State::Failed { .. } => ("Start camera", Some(UiAction::StartCamera)),
        State::Running { .. } => ("Stop camera", Some(UiAction::StopCamera)),
        State::Starting => ("Starting…", None),
        State::Stopping => ("Stopping…", None),
    }
}

fn start_stop_enabled(state: &State, busy: bool, selected: Option<usize>, scanning: bool) -> bool {
    if busy {
        return false;
    }
    match state {
        State::Stopped | State::Failed { .. } => selected.is_some() && !scanning,
        State::Running { .. } => true,
        State::Starting | State::Stopping => false,
    }
}

/// One short line directly under the Start/Stop button, shown only while an
/// error exists. Clicking Start clears it because the state leaves `Failed`.
fn error_line(status: &Status) -> Option<(String, bool, bool)> {
    if let State::Failed { kind, message } = &status.state {
        Some((format!("{}: {message}", failure_reason(*kind)), true, false))
    } else if status.not_responding {
        Some(("Camera is not responding".into(), false, true))
    } else {
        None
    }
}

fn failure_reason(kind: FailureKind) -> &'static str {
    match kind {
        FailureKind::OpenFailed => "Could not open the camera",
        FailureKind::DeviceLost => "Camera disconnected",
        FailureKind::ReadError => "Camera read error",
        FailureKind::InferenceSetupFailed => "Tracking setup failed",
    }
}

#[cfg(test)]
mod tests;
