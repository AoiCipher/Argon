//! Shared controls. Every function returns the real widget's response so
//! callers can react to interaction without reaching past the helper.

use egui::{ComboBox, Frame, Layout, Response, Ui, Widget};

use super::theme;

/// A grouped card with a weak small title.
pub fn card(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui)) {
    card_body(ui, |ui| {
        ui.label(egui::RichText::new(title).small().color(theme::text_weak()));
        ui.add_space(4.0);
        add_contents(ui);
    });
}

/// A grouped card without a title, for tabs whose bar already names the section.
pub fn card_body(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    Frame::group(ui.style())
        .fill(theme::card_fill())
        .stroke(theme::card_stroke())
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

/// A dropdown whose unselected prompt is `label`. `selected` is the index into
/// `items`; returns the newly chosen index only when the user changes it.
pub fn dropdown(
    ui: &mut Ui,
    salt: &str,
    label: &str,
    items: &[String],
    selected: Option<usize>,
) -> Option<usize> {
    let current = selected
        .and_then(|index| items.get(index))
        .cloned()
        .unwrap_or_else(|| label.to_owned());
    let mut chosen = None;
    ComboBox::from_id_salt(salt)
        .selected_text(current)
        .width((ui.available_width() - 104.0).max(112.0))
        .show_ui(ui, |ui| {
            for (index, item) in items.iter().enumerate() {
                if ui
                    .selectable_label(selected == Some(index), item.clone())
                    .clicked()
                {
                    chosen = Some(index);
                }
            }
        });
    chosen
}

#[allow(dead_code)]
pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    let button = egui::Button::new(label).min_size(egui::vec2(0.0, theme::BUTTON_MIN_HEIGHT));
    ui.add(button)
}

/// A one-line row with the label on the left and `content` on the right.
#[allow(dead_code)]
pub fn labeled_row(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
        ui.label(egui::RichText::new(label).color(theme::text_weak()));
        content(ui);
    });
}

/// A full-width status readout. Colors follow the message kind so problems
/// read at a glance.
pub fn status_line(ui: &mut Ui, text: &str, failed: bool, warn: bool) {
    let color = theme::status_text(failed, warn);
    egui::Label::new(egui::RichText::new(text).color(color))
        .wrap()
        .ui(ui);
}

/// Keep a long path or name inside one row; the caller can put the full value
/// on hover.
pub fn middle_truncate(value: &str, max_chars: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= max_chars {
        return value.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let head = keep / 2;
    let tail = keep - head;
    format!(
        "{}…{}",
        chars[..head].iter().collect::<String>(),
        chars[chars.len() - tail..].iter().collect::<String>()
    )
}
