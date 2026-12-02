use super::popup::popup_body;
use super::state::{
    AppSnapshot, DeviceList, ExpressionSnapshot, ModelSnapshot, RuntimeInfo, Tab, UiState,
};
use crate::ort::service::{State, Status};

pub(crate) fn frame() -> (UiState, Status, DeviceList) {
    let state = UiState {
        settings_open: true,
        tab: Tab::Camera,
        selected_device: Some(0),
        ..Default::default()
    };
    let status = Status {
        generation: 1,
        state: State::Stopped,
        not_responding: false,
    };
    let devices = DeviceList {
        items: vec!["USB Camera".into()],
        indexes: vec![0],
        ..Default::default()
    };
    (state, status, devices)
}

pub(crate) fn draw_body(
    state: &UiState,
    status: &Status,
    devices: &DeviceList,
    runtime: &RuntimeInfo,
    height: f32,
) -> String {
    draw_body_with(
        state,
        status,
        devices,
        runtime,
        &ModelSnapshot::default(),
        &ExpressionSnapshot::default(),
        &AppSnapshot::default(),
        height,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_body_with(
    state: &UiState,
    status: &Status,
    devices: &DeviceList,
    runtime: &RuntimeInfo,
    models: &ModelSnapshot,
    expressions: &ExpressionSnapshot,
    app: &AppSnapshot,
    height: f32,
) -> String {
    let ctx = egui::Context::default();
    let mut all_text = String::new();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, height),
        )),
        time: Some(1.0),
        ..Default::default()
    };
    let _ = ctx.run_ui(input.clone(), |root| {
        let mut actions = Vec::new();
        let _ = popup_body(
            root,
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
    let response = ctx.run_ui(input, |root| {
        let mut actions = Vec::new();
        let _ = popup_body(
            root,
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
    for shape in &response.shapes {
        if let egui::epaint::Shape::Text(text) = &shape.shape {
            all_text.push_str(text.galley.text());
            all_text.push('\n');
        }
    }
    all_text
}

/// Text plus the lowest visible point of any drawn shape. Used to check that
/// a tall tab is clipped to the popup instead of spilling past its bounds.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_body_metrics(
    state: &UiState,
    status: &Status,
    devices: &DeviceList,
    runtime: &RuntimeInfo,
    models: &ModelSnapshot,
    expressions: &ExpressionSnapshot,
    app: &AppSnapshot,
    height: f32,
) -> (String, f32) {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, height),
        )),
        time: Some(1.0),
        ..Default::default()
    };
    let _ = ctx.run_ui(input.clone(), |root| {
        let mut actions = Vec::new();
        let _ = popup_body(
            root,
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
    let response = ctx.run_ui(input, |root| {
        let mut actions = Vec::new();
        let _ = popup_body(
            root,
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
    let mut text = String::new();
    let mut lowest: f32 = 0.0;
    for clipped in &response.shapes {
        if let egui::epaint::Shape::Text(shape) = &clipped.shape {
            text.push_str(shape.galley.text());
            text.push('\n');
        }
        let shadow = matches!(&clipped.shape, egui::epaint::Shape::Vec(shapes)
            if shapes.iter().any(|shape| matches!(shape, egui::epaint::Shape::Rect(rect)
                if rect.blur_width > 0.0)));
        if shadow {
            continue;
        }
        let bounds = clipped.shape.visual_bounding_rect();
        let clip = clipped.clip_rect;
        if bounds.max.y > clip.min.y && bounds.min.y < clip.max.y {
            lowest = lowest.max(bounds.max.y.min(clip.max.y));
        }
    }
    (text, lowest)
}
