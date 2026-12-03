use egui::scroll_area::{ScrollArea, ScrollBarVisibility};
use egui::{Area, Frame, Ui};

use crate::ort::service::Status;

use super::app_settings;
use super::camera_tab;
use super::model_tab;
use super::state::{
    AppSnapshot, DeviceList, ExpressionSnapshot, ModelSnapshot, RuntimeInfo, Tab, UiAction, UiState,
};
use super::theme;

#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &egui::Context,
    state: &UiState,
    status: &Status,
    devices: &DeviceList,
    runtime: &RuntimeInfo,
    models: &ModelSnapshot,
    expressions: &ExpressionSnapshot,
    app: &AppSnapshot,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    Area::new(egui::Id::new("argon-settings-button"))
        .anchor(egui::Align2::LEFT_BOTTOM, [12.0, -12.0])
        .fade_in(false)
        .show(ctx, |ui| {
            let button =
                egui::Button::new(egui::RichText::new("⚙  Settings").color(theme::TEXT_ON_ACCENT))
                    .fill(theme::ACCENT)
                    .min_size(egui::vec2(112.0, theme::BUTTON_MIN_HEIGHT));
            if ui.add(button).clicked() {
                actions.push(UiAction::ToggleSettings);
            }
        });
    if !state.settings_open {
        preview_warning(ctx, state, &mut actions);
        return actions;
    }

    // The popup floats above the launcher with a clear gap; the shell stays put
    // while only its body scrolls.
    Area::new(egui::Id::new("argon-settings-popup"))
        .anchor(egui::Align2::LEFT_BOTTOM, [12.0, -62.0])
        .default_width(theme::POPUP_WIDTH)
        .fade_in(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_width(theme::POPUP_WIDTH);
            popup_body(
                ui,
                state,
                status,
                devices,
                runtime,
                models,
                expressions,
                app,
                &mut actions,
            );
        });

    actions
}

/// The popup's contents, drawn directly into a Ui. Kept separate from the
/// floating Area so it is testable in a plain headless frame.
#[allow(clippy::too_many_arguments)]
pub(super) fn popup_body(
    ui: &mut Ui,
    state: &UiState,
    status: &Status,
    devices: &DeviceList,
    runtime: &RuntimeInfo,
    models: &ModelSnapshot,
    expressions: &ExpressionSnapshot,
    app: &AppSnapshot,
    actions: &mut Vec<UiAction>,
) -> egui::InnerResponse<()> {
    preview_warning(ui.ctx(), state, actions);
    let panel = Frame::window(ui.style())
        .fill(theme::panel_fill())
        .stroke(theme::stroke())
        .inner_margin(14.0);
    ui.set_width(theme::POPUP_WIDTH);
    let viewport = ui.ctx().input(|i| i.viewport_rect().height());
    let max_h = (viewport * 0.94).clamp(180.0, (viewport - 76.0).max(180.0));
    ui.set_max_height(max_h);
    panel.show(ui, |ui| {
        ui.set_width(theme::POPUP_WIDTH - 28.0);

        // Tabs stay put; only the body below them scrolls.
        let top = ui.min_rect().min.y;
        ui.scope(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(5.0, 4.0);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.horizontal(|ui| {
                for tab in Tab::ALL {
                    let button = egui::Button::selectable(
                        state.tab == tab,
                        egui::RichText::new(tab.title()).small(),
                    )
                    .min_size(egui::vec2(0.0, theme::TAB_MIN_HEIGHT));
                    if ui.add(button).clicked() {
                        actions.push(UiAction::SelectTab(tab));
                    }
                }
            });
        });
        ui.separator();
        let header_h = ui.min_rect().max.y - top;
        ScrollArea::vertical()
            .id_salt("argon-settings-body")
            .max_height((max_h - header_h - 28.0).max(60.0))
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| {
                tab_body(
                    ui,
                    state,
                    status,
                    devices,
                    runtime,
                    models,
                    expressions,
                    app,
                    actions,
                );
            });
    })
}

#[allow(clippy::too_many_arguments)]
fn tab_body(
    ui: &mut Ui,
    state: &UiState,
    status: &Status,
    devices: &DeviceList,
    runtime: &RuntimeInfo,
    models: &ModelSnapshot,
    expressions: &ExpressionSnapshot,
    app: &AppSnapshot,
    actions: &mut Vec<UiAction>,
) {
    ui.set_min_width(theme::POPUP_WIDTH - 56.0);
    ui.vertical(|ui| {
        ui.set_width(ui.available_width());
        match state.tab {
            Tab::Camera => actions.extend(camera_tab::show(ui, state, status, devices)),
            Tab::Model => model_tab::show(ui, state, models, actions),
            Tab::ModelSettings => model_tab::show_settings(
                ui,
                expressions,
                &state.background_path,
                state.background_missing,
                &state.background_message,
                actions,
            ),
            Tab::AppSettings => app_settings::show(ui, runtime, app, actions),
        }
    });
}

fn preview_warning(ctx: &egui::Context, state: &UiState, actions: &mut Vec<UiAction>) {
    if !state.preview_warning {
        return;
    }
    let response = egui::Modal::new(egui::Id::new("argon-preview-warning")).show(ctx, |ui| {
        ui.label("Warning: this is direct camera feed, no filter or anything!");
        ui.horizontal(|ui| {
            if ui.button("Okay").clicked() {
                actions.push(UiAction::ConfirmPreviewWarning);
            }
            if ui.button("Close").clicked() {
                actions.push(UiAction::ClosePreviewWarning);
            }
        });
    });
    if response.should_close() {
        actions.push(UiAction::ClosePreviewWarning);
    }
}
