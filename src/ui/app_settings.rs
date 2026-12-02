//! The App settings tab: readable controls over the canonical TOML values.
//! Reads snapshots and emits actions; never touches the service directly.

use egui::{Key, RichText, Ui};

use super::state::{AppSnapshot, AppSwitch, UiAction};
use super::theme;
use super::widgets::{card, dropdown, middle_truncate};

pub fn show(
    ui: &mut Ui,
    runtime: &super::RuntimeInfo,
    app: &AppSnapshot,
    actions: &mut Vec<UiAction>,
) {
    card(ui, "Face tracking", |ui| {
        setting(ui, "Face tracking runs on", |ui| {
            if let Some(position) = dropdown(
                ui,
                "run-on",
                "Select…",
                &app.run_on_options,
                app.run_on_selected,
            ) {
                actions.push(UiAction::SetRunOn(position));
            }
        });
        let device = runtime
            .active_label
            .as_ref()
            .map(|label| format!("Running on {label}"))
            .or_else(|| {
                app.run_on_selected
                    .and_then(|position| app.run_on_options.get(position).cloned())
                    .map(|label| format!("Selected {label}"))
            });
        if let Some(device) = device {
            ui.label(
                RichText::new(middle_truncate(&device, 48))
                    .small()
                    .color(theme::text_weak()),
            )
            .on_hover_text(&device);
        }
        hint(ui, "Graphics card is faster. CPU works everywhere.");
        hint(ui, "Changes apply right away.");

        setting(ui, "Model", |ui| {
            if app.landmarker_options.is_empty() {
                ui.label(
                    RichText::new("No ONNX models found in assets/model")
                        .small()
                        .color(theme::text_weak()),
                );
                if ui.button("Rescan").clicked() {
                    actions.push(UiAction::RescanModels);
                }
            } else {
                let enabled = app.landmarker_loading.is_none();
                ui.add_enabled_ui(enabled, |ui| {
                    if let Some(position) = dropdown(
                        ui,
                        "landmarker",
                        "Select…",
                        &app.landmarker_options,
                        app.landmarker_selected,
                    ) {
                        actions.push(UiAction::SetLandmarker(position));
                    }
                });
                if ui.button("Rescan").clicked() {
                    actions.push(UiAction::RescanModels);
                }
            }
        });
        hint(
            ui,
            "assets/model/<name>.onnx or assets/model/<folder>/<name>.onnx",
        );
        if let Some(label) = &app.landmarker_loading {
            hint(ui, &format!("Loading model: {label}…"));
        }
        if let Some(error) = &app.landmarker_error {
            hint(ui, &format!("Could not load model: {error}"));
        }
        if let Some(id) = &app.landmarker_missing {
            hint(
                ui,
                &format!("Saved model {id} was not found; using the default model."),
            );
        }
        setting(ui, "Movement smoothing", |ui| {
            if let Some(position) = dropdown(
                ui,
                "smoothing",
                "Select…",
                &app.smoothing_options,
                app.smoothing_selected,
            ) {
                actions.push(UiAction::SetSmoothing(position));
            }
        });
        hint(
            ui,
            "Smooths out shaky tracking. Higher means steadier, but the model reacts a little later.",
        );
        if !app.run_on_reason.is_empty() {
            hint(ui, &app.run_on_reason);
        }
    });

    card(ui, "Performance", |ui| {
        hint(
            ui,
            "Battery saver uses less power. Smooth looks best but uses more.",
        );
        setting(ui, "Performance mode", |ui| {
            if let Some(position) = dropdown(
                ui,
                "preset",
                "Select…",
                &app.preset_options,
                app.preset_selected,
            ) {
                actions.push(UiAction::SetPreset(position));
            }
        });
        number(
            ui,
            "Warn when FPS drops below",
            "low_fps_threshold",
            &app.low_fps_threshold,
            false,
            "fps",
            actions,
        );
    });

    card(ui, "Effects", |ui| {
        toggle(
            ui,
            "Auto blink",
            app.switches.blink,
            AppSwitch::Blink,
            actions,
        );
        hint(ui, "Blinks at rest and when a blink is detected.");
        toggle(
            ui,
            "Auto breath",
            app.switches.breath,
            AppSwitch::Breath,
            actions,
        );
        hint(ui, "Adds a slow breathing motion.");
        setting(ui, "Blink detection", |ui| {
            if let Some(position) = dropdown(
                ui,
                "blink-sensitivity",
                "Select…",
                &app.blink_options,
                app.blink_selected,
            ) {
                actions.push(UiAction::SetBlinkSensitivity(position));
            }
        });
        if ui
            .add(egui::Button::new("Recenter").min_size(egui::vec2(0.0, theme::BUTTON_MIN_HEIGHT)))
            .clicked()
        {
            actions.push(UiAction::Recenter);
        }
        hint(
            ui,
            "Re-reads the face position from the current camera feed.",
        );
    });

    card(ui, "Display", |ui| {
        toggle(
            ui,
            "Show FPS",
            app.switches.show_fps,
            AppSwitch::ShowFps,
            actions,
        );
        toggle(
            ui,
            "Highlight low FPS",
            app.switches.low_fps_warning,
            AppSwitch::LowFpsWarning,
            actions,
        );
        setting(ui, "Max texture size", |ui| {
            if let Some(position) = dropdown(
                ui,
                "texture-size",
                "Select…",
                &app.texture_options,
                app.texture_selected,
            ) {
                actions.push(UiAction::SetTextureSize(position));
            }
        });
        hint(
            ui,
            "Higher keeps more detail when zoomed in, but uses more memory. Low is for weak PCs; Maximum is for strong PCs and 8K models. Applies the next time the model loads.",
        );
    });

    card(ui, "Advanced", |ui| {
        path_row(
            ui,
            "Settings",
            &app.settings_path,
            UiAction::OpenSettingsFile,
            actions,
        );
        path_row(
            ui,
            "Assets",
            &app.assets_root,
            UiAction::OpenAssetsFolder,
            actions,
        );
        let mut debug = app.debug;
        if ui.checkbox(&mut debug, "Verbose logs").clicked() {
            actions.push(UiAction::SetDebug(debug));
        }
        hint(ui, "Verbose logs start with the next launch.");

        ui.add_space(theme::SPACE_SMALL);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !app.reset_confirming,
                    egui::Button::new("Restore defaults")
                        .min_size(egui::vec2(0.0, theme::BUTTON_MIN_HEIGHT)),
                )
                .clicked()
            {
                actions.push(UiAction::ArmReset);
            }
            let confirm = egui::Button::new("Confirm restore")
                .fill(theme::danger())
                .min_size(egui::vec2(0.0, theme::BUTTON_MIN_HEIGHT));
            if ui.add_enabled(app.reset_confirming, confirm).clicked() {
                actions.push(UiAction::ResetSettings);
            }
        });
        hint(ui, "Restores settings, saved choices, and expression keys.");
    });

    if app.reset_confirming {
        ui.input(|input| {
            if input.key_pressed(Key::Escape) {
                actions.push(UiAction::CancelReset);
            }
        });
    }
}

fn setting(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    ui.label(label);
    ui.horizontal(|ui| {
        ui.set_width(ui.available_width());
        content(ui);
    });
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(theme::text_weak()));
}

fn toggle(ui: &mut Ui, label: &str, value: bool, switch: AppSwitch, actions: &mut Vec<UiAction>) {
    let mut state = value;
    if ui.checkbox(&mut state, label).clicked() {
        actions.push(UiAction::ToggleSwitch(switch));
    }
}

fn number(
    ui: &mut Ui,
    label: &str,
    key: &'static str,
    value: &str,
    positive: bool,
    unit: &str,
    actions: &mut Vec<UiAction>,
) {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut text = value.to_owned();
        let response = ui.add(egui::TextEdit::singleline(&mut text).desired_width(88.0));
        if !unit.is_empty() {
            ui.label(RichText::new(unit).small().color(theme::text_weak()));
        }
        let valid = text
            .trim()
            .parse::<u32>()
            .is_ok_and(|number| !positive || number > 0);
        let enter = response.has_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        if valid && response.changed() && (enter || response.lost_focus()) {
            actions.push(UiAction::SetNumber(key, text.trim().to_owned()));
        }
        if !valid {
            hint(ui, "Enter a whole number greater than zero where required.");
        }
    });
}

fn path_row(ui: &mut Ui, label: &str, path: &str, open: UiAction, actions: &mut Vec<UiAction>) {
    ui.label(label);
    ui.label(
        RichText::new(middle_truncate(path, 42))
            .small()
            .color(theme::text_weak()),
    )
    .on_hover_text(path);
    if ui.button("Open file location").clicked() {
        actions.push(open);
    }
}
