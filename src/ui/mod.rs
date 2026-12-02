//! UI state, the action vocabulary, and the popup shell. The window manager
//! owns the egui context; this module only draws and returns actions.

pub mod app_settings;
pub mod camera_tab;
mod model_tab;
mod popup;
mod state;
pub mod theme;
pub mod widgets;

pub use popup::show;
pub use state::{
    AppSnapshot, AppSwitch, AppSwitchState, DeviceList, ExpressionRow, ExpressionSnapshot,
    ModelInfo, ModelSnapshot, RuntimeInfo, Tab, UiAction, UiState,
};

/// FPS readout for the character preview, opposite the bottom-left settings button.
pub fn fps(ctx: &egui::Context, fps: Option<u32>, warning: f32) {
    let Some(fps) = fps else {
        return;
    };
    let weak = theme::text_weak();
    let danger = theme::danger();
    let mix = |from: u8, to: u8| (from as f32 + (to as f32 - from as f32) * warning) as u8;
    let color = egui::Color32::from_rgb(
        mix(weak.r(), danger.r()),
        mix(weak.g(), danger.g()),
        mix(weak.b(), danger.b()),
    );
    egui::Area::new(egui::Id::new("argon-fps"))
        .anchor(egui::Align2::RIGHT_TOP, [-12.0, 12.0])
        .fade_in(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::panel_fill())
                .stroke(theme::stroke())
                .inner_margin(egui::vec2(8.0, 4.0))
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!("{fps:>3} FPS"))
                            .font(egui::FontId::monospace(12.0))
                            .color(color),
                    );
                });
        });
}

#[cfg(test)]
pub(crate) mod tests_support;

#[cfg(test)]
mod tests;
