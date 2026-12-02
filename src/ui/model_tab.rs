//! Model and Model settings tabs: snapshots in, actions out.

use egui::{Frame, RichText, ScrollArea, Stroke, TextureHandle, Ui, Vec2};

use super::state::{ExpressionSnapshot, ModelSnapshot, UiAction, UiState};
use super::theme;
use super::widgets::{card, card_body, middle_truncate};
use crate::settings::Keybind;

const PICTURE_SIDE: f32 = 44.0;

pub fn show(ui: &mut Ui, state: &UiState, models: &ModelSnapshot, actions: &mut Vec<UiAction>) {
    card_body(ui, |ui| {
        if models.items.is_empty() {
            ui.label(
                RichText::new("No characters found in assets/character/").color(theme::text_weak()),
            );
        } else {
            ScrollArea::vertical()
                .id_salt("argon-model-rows")
                .max_height(260.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (position, info) in models.items.iter().enumerate() {
                        model_row(ui, state, models, info, position, actions);
                    }
                });
        }

        let selected = selected_position(state, models);
        ui.add_space(theme::SPACE_SMALL);
        ui.vertical_centered(|ui| {
            let label = render_label(models, selected);
            let enabled = models.loading.is_none() && selected.is_some();
            let text = if enabled {
                RichText::new(label).color(theme::TEXT_ON_ACCENT)
            } else {
                RichText::new(label).color(theme::text_weak())
            };
            let render = egui::Button::new(text)
                .fill(theme::ACCENT)
                .min_size(Vec2::new(0.0, theme::BUTTON_MIN_HEIGHT));
            if ui.add_enabled(enabled, render).clicked()
                && let Some(position) = selected
            {
                match (models.items.get(position), models.active.as_deref()) {
                    (Some(info), Some(active)) if info.id == active => {
                        actions.push(UiAction::UnloadModel)
                    }
                    _ => actions.push(UiAction::RenderModel(position)),
                }
            }
            if ui
                .add(
                    egui::Button::new("Show model folder")
                        .min_size(Vec2::new(0.0, theme::BUTTON_MIN_HEIGHT)),
                )
                .clicked()
            {
                actions.push(UiAction::ShowModelFolder);
            }
        });
        if let Some(position) = selected
            && let Some(reason) = models.items[position].load_error.as_deref()
        {
            ui.add_space(theme::SPACE_SMALL);
            ui.label(RichText::new(reason).color(theme::danger()));
        }
    });
}

fn selected_position(state: &UiState, models: &ModelSnapshot) -> Option<usize> {
    state
        .selected_model
        .or(models.selected)
        .filter(|position| *position < models.items.len())
}

fn render_label(models: &ModelSnapshot, selected: Option<usize>) -> &'static str {
    if models.loading.is_some() {
        "Loading…"
    } else if selected
        .and_then(|position| models.items.get(position))
        .is_some_and(|info| Some(info.id.as_str()) == models.active.as_deref())
    {
        "Unrender model"
    } else {
        "Render model"
    }
}

fn model_row(
    ui: &mut Ui,
    state: &UiState,
    models: &ModelSnapshot,
    info: &super::state::ModelInfo,
    position: usize,
    actions: &mut Vec<UiAction>,
) {
    let selected = selected_position(state, models) == Some(position);
    let active = models.active.as_deref() == Some(info.id.as_str());
    let fill = if selected {
        theme::ACCENT.gamma_multiply(0.22)
    } else {
        theme::card_fill()
    };
    let stroke = if selected {
        Stroke::new(2.0, theme::ACCENT)
    } else {
        theme::card_stroke()
    };
    let status = if models.loading.as_deref() == Some(info.id.as_str()) {
        RichText::new("Loading…").small().color(theme::ACCENT)
    } else if active {
        RichText::new("● Rendering").small().color(theme::ACCENT)
    } else if info.load_error.is_some() {
        RichText::new("⚠ Load failed")
            .small()
            .color(theme::danger())
    } else {
        RichText::new("○ Ready").small().color(theme::text_weak())
    };

    let inner = Frame::group(ui.style())
        .fill(fill)
        .stroke(stroke)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::SPACE_SMALL;
                draw_picture(ui, info.picture.as_deref());
                ui.vertical(|ui| {
                    ui.label(RichText::new(&info.name).strong());
                    ui.label(status);
                });
            });
        });
    let click = ui.interact(
        inner.response.rect,
        egui::Id::new(("argon-model-card", position)),
        egui::Sense::click(),
    );
    if click.clicked() {
        actions.push(UiAction::SelectModel(position));
    }
    if click.double_clicked() {
        actions.push(UiAction::RenderModel(position));
    }
    if let Some(reason) = &info.load_error {
        click.on_hover_text(reason);
    }
}

/// Only draw a picture when the folder actually has one; no placeholder.
fn draw_picture(ui: &mut Ui, path: Option<&str>) {
    if let Some(texture) = path.and_then(|path| picture_texture(ui, path)) {
        ui.add(
            egui::Image::new((texture.id(), texture.size_vec2()))
                .fit_to_exact_size(Vec2::splat(PICTURE_SIDE)),
        );
    }
}

/// Pictures are decoded once per egui context and kept by their file path.
fn picture_texture(ui: &Ui, path: &str) -> Option<TextureHandle> {
    let ctx = ui.ctx();
    let id = egui::Id::new(("argon-model-picture", path));
    if let Some(texture) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return Some(texture);
    }
    let decoded = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?
        .thumbnail(96, 96)
        .to_rgba8();
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [decoded.width() as usize, decoded.height() as usize],
        decoded.as_raw(),
    );
    let texture = ctx.load_texture(path, image, Default::default());
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    Some(texture)
}

pub fn show_settings(
    ui: &mut Ui,
    expressions: &ExpressionSnapshot,
    background_path: &str,
    background_missing: bool,
    background_message: &str,
    actions: &mut Vec<UiAction>,
) {
    card(ui, "Background", |ui| {
        ui.horizontal(|ui| {
            if ui.button("Choose background").clicked() {
                actions.push(UiAction::ChooseBackground);
            }
            let clear_enabled = !background_path.is_empty();
            if ui
                .add_enabled(clear_enabled, egui::Button::new("Clear background"))
                .clicked()
            {
                actions.push(UiAction::ClearBackground);
            }
        });
        let name = if background_path.is_empty() {
            "None".to_owned()
        } else {
            std::path::Path::new(background_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(background_path)
                .to_owned()
        };
        ui.label(name);
        if background_missing {
            ui.label(
                egui::RichText::new("Background file not found.")
                    .small()
                    .color(theme::warning()),
            );
        }
        if !background_message.is_empty() {
            ui.label(
                egui::RichText::new(background_message)
                    .small()
                    .color(theme::warning()),
            );
        }
        // background_message passed via UiState not available here; caller could extend later.
        if ui.button("Reset view").clicked() {
            actions.push(UiAction::ResetView);
        }
    });

    card(
        ui,
        &format!("Expressions · {}", middle_truncate(&expressions.model, 24)),
        |ui| {
            if expressions.rows.is_empty() {
                ui.label(
                RichText::new(
                    "This model doesn't have toggleable expressions, or Argon can't read them correctly.",
                )
                .color(theme::text_weak()),
            );
            }
            if expressions.rows.is_empty() {
                return;
            }

            let mut search = expressions.search.clone();
            let response =
                ui.add(egui::TextEdit::singleline(&mut search).hint_text("Search expressions"));
            if response.changed() {
                actions.push(UiAction::SetExpressionSearch(search));
            }

            ui.separator();
            let query = expressions.search.to_lowercase();
            let visible: Vec<(usize, &super::state::ExpressionRow)> = expressions
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| {
                    query.is_empty()
                        || row.name.to_lowercase().contains(&query)
                        || row.file.to_lowercase().contains(&query)
                        || row.key.to_lowercase().contains(&query)
                })
                .collect();
            ScrollArea::vertical()
                .id_salt("argon-expression-rows")
                .max_height(224.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (position, row) in visible {
                        expression_row(ui, position, row, expressions, actions);
                    }
                });

            #[cfg(not(windows))]
            ui.label(
                RichText::new(
                    "Global hotkeys are Windows-only. Expression keys work while Argon is focused.",
                )
                .small()
                .color(theme::text_weak()),
            );

            ui.separator();
            ui.horizontal(|ui| {
                let clear_key = if expressions.clear_all_key.is_empty() {
                    "Set keybind"
                } else {
                    expressions.clear_all_key.as_str()
                };
                keybind_button(
                    ui,
                    clear_key,
                    expressions.capturing.is_none() && !expressions.capturing_clear_all,
                    UiAction::CaptureClearAll(String::new()),
                    actions,
                );
                keybind_button(
                    ui,
                    "Clear all expressions",
                    expressions.capturing.is_none() && !expressions.capturing_clear_all,
                    UiAction::ClearExpressions,
                    actions,
                );
            });
            if !expressions.clear_all_error.is_empty() {
                ui.label(
                    RichText::new(&expressions.clear_all_error)
                        .small()
                        .color(theme::warning()),
                );
            }
            if let Some(conflict) = &expressions.conflict {
                ui.label(RichText::new(conflict).small().color(theme::warning()));
                if ui.button("Replace it").clicked() {
                    actions.push(UiAction::ReplaceConflict);
                }
            }
        },
    );

    // Key capture is read here so it works even while another app has focus.
    if expressions.capturing.is_some() || expressions.capturing_clear_all {
        ui.input(|input| {
            if input.key_pressed(egui::Key::Escape) {
                actions.push(UiAction::CancelCapture);
                return;
            }
            let binding = input
                .keys_down
                .iter()
                .filter(|key| !matches!(key, egui::Key::Escape))
                .map(|key| Keybind::from_egui(*key, &input.modifiers))
                .find(|binding| !binding.key.is_empty());
            if let Some(binding) = binding {
                let display = binding.display();
                if expressions.capturing_clear_all {
                    actions.push(UiAction::CaptureClearAll(display));
                } else if let Some(position) = expressions.capturing {
                    actions.push(UiAction::CaptureExpression(position, display));
                }
            }
        });
    }
}

fn expression_stroke(active: bool) -> Stroke {
    if active {
        Stroke::new(2.0, theme::ACCENT)
    } else {
        theme::card_stroke()
    }
}

fn keybind_button(
    ui: &mut Ui,
    label: &str,
    enabled: bool,
    action: UiAction,
    actions: &mut Vec<UiAction>,
) {
    let button = egui::Button::new(RichText::new(label).small())
        .min_size(Vec2::new(0.0, theme::BUTTON_MIN_HEIGHT));
    if ui.add_enabled(enabled, button).clicked() {
        actions.push(action);
    }
}

fn expression_row(
    ui: &mut Ui,
    position: usize,
    row: &super::state::ExpressionRow,
    expressions: &ExpressionSnapshot,
    actions: &mut Vec<UiAction>,
) {
    Frame::group(ui.style())
        .fill(theme::card_fill())
        .stroke(expression_stroke(row.active))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let name = middle_truncate(&row.name, 15);
                let response = ui.add(
                    egui::Label::new(RichText::new(name).small())
                        .sense(egui::Sense::hover())
                        .truncate(),
                );
                ui.allocate_space(egui::vec2((104.0 - response.rect.width()).max(0.0), 0.0));
                response.on_hover_text(&row.file);

                if file_differs(&row.name, &row.file) {
                    ui.label(
                        RichText::new(middle_truncate(&row.file, 14))
                            .small()
                            .color(theme::text_weak()),
                    )
                    .on_hover_text(&row.file);
                }

                let capturing = expressions.capturing == Some(position);
                let key = if capturing {
                    "Press a key…"
                } else if row.bound {
                    row.key.as_str()
                } else {
                    "Set keybind"
                };
                keybind_button(
                    ui,
                    key,
                    !capturing && !expressions.capturing_clear_all,
                    UiAction::CaptureExpression(position, String::new()),
                    actions,
                );
                if ui
                    .add_enabled(
                        expressions.capturing.is_none() && !expressions.capturing_clear_all,
                        egui::Button::new("Try").min_size(Vec2::new(0.0, theme::BUTTON_MIN_HEIGHT)),
                    )
                    .clicked()
                {
                    actions.push(UiAction::TryExpression(position));
                }
                if let Some(owner) = &row.conflict {
                    ui.label(RichText::new("In use").small().color(theme::warning()))
                        .on_hover_text(format!("Also bound to {owner}"));
                }
            });
        });
}

fn file_differs(name: &str, file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    let stem = lower
        .strip_suffix(".exp3.json")
        .or_else(|| lower.strip_suffix(".exp.json"))
        .unwrap_or(lower.strip_suffix(".json").unwrap_or(&lower));
    let normalize = |value: &str| value.replace(['_', '-', ' '], "");
    normalize(stem) != normalize(&name.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::ModelInfo;

    fn models(active: Option<&str>, selected: Option<usize>) -> ModelSnapshot {
        ModelSnapshot {
            items: vec![ModelInfo {
                id: "NaraXZ".into(),
                name: "Nara XZ".into(),
                ..Default::default()
            }],
            selected,
            active: active.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn middle_truncate_keeps_both_ends() {
        assert_eq!(middle_truncate("C:/short/models", 46), "C:/short/models");
        assert_eq!(middle_truncate("abcdefghij", 5), "ab…ij");
    }

    #[test]
    fn file_is_hidden_when_it_only_repeats_the_name() {
        assert!(!file_differs("Smile", "smile.exp.json"));
        assert!(file_differs("Smile", "joy.exp.json"));
    }

    #[test]
    fn render_button_labels_follow_the_selected_model() {
        assert_eq!(render_label(&models(None, None), None), "Render model");
        assert_eq!(
            render_label(&models(None, Some(0)), Some(0)),
            "Render model"
        );
        assert_eq!(
            render_label(&models(Some("NaraXZ"), Some(0)), Some(0)),
            "Unrender model"
        );
    }

    #[test]
    fn only_active_expression_rows_get_an_accent_outline() {
        assert_eq!(expression_stroke(true).color, theme::ACCENT);
        assert_eq!(expression_stroke(true).width, 2.0);
        assert_eq!(expression_stroke(false).color, theme::card_stroke().color);
        assert_eq!(expression_stroke(false).width, theme::card_stroke().width);
    }
}
