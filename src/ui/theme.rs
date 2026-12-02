//! Central egui look: one accent, calm dark surfaces, touch-friendly controls.
//! Every widget inherits from here; nothing restyles widgets at the call site.

use egui::{Color32, FontId, Stroke, TextStyle, Vec2, Visuals};
use std::collections::BTreeMap;

pub const BODY_PX: f32 = 16.0;
pub const BUTTON_MIN_HEIGHT: f32 = 34.0;
pub const TAB_MIN_HEIGHT: f32 = 32.0;
pub const POPUP_WIDTH: f32 = 340.0;
pub const SPACE_SMALL: f32 = 6.0;

pub const ACCENT: Color32 = Color32::from_rgb(0x4c, 0x9e, 0xd8);
/// Near-white text on the accent button: ≥4.5:1 against ACCENT.
pub const TEXT_ON_ACCENT: Color32 = Color32::from_rgb(0x0b, 0x18, 0x22);
const SURFACE: Color32 = Color32::from_rgba_premultiplied(0x18, 0x1c, 0x22, 0xf2);
const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe9, 0xee);
const TEXT_WEAK: Color32 = Color32::from_rgb(0x9a, 0xa4, 0xb0);
const STROKE: Color32 = Color32::from_rgb(0x34, 0x3b, 0x45);
const CONTROL: Color32 = Color32::from_rgb(0x25, 0x2b, 0x34);
const CONTROL_HOVER: Color32 = Color32::from_rgb(0x2f, 0x37, 0x42);
const CARD: Color32 = Color32::from_rgb(0x1e, 0x24, 0x2c);
const WARNING: Color32 = Color32::from_rgb(0xe5, 0xa5, 0x3a);
const DANGER: Color32 = Color32::from_rgb(0xe2, 0x6b, 0x5e);

#[allow(dead_code)]
pub fn warning() -> Color32 {
    WARNING
}

pub fn danger() -> Color32 {
    DANGER
}

pub fn text_weak() -> Color32 {
    TEXT_WEAK
}

pub fn panel_fill() -> Color32 {
    SURFACE
}

pub fn card_fill() -> Color32 {
    CARD
}

pub fn card_stroke() -> Stroke {
    Stroke::new(1.0, STROKE)
}

pub fn stroke() -> Stroke {
    Stroke::new(1.0, STROKE)
}

pub fn status_text(failed: bool, warn: bool) -> Color32 {
    if failed {
        DANGER
    } else if warn {
        WARNING
    } else {
        TEXT_WEAK
    }
}

pub fn install(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.visuals = visuals();
        style.text_styles = text_styles();
        style.spacing.item_spacing = Vec2::new(8.0, 10.0);
        style.spacing.button_padding = Vec2::new(12.0, 7.0);
        style.spacing.interact_size = Vec2::new(40.0, BUTTON_MIN_HEIGHT);
        style.spacing.combo_width = POPUP_WIDTH - 64.0;
    });
}

fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.panel_fill = SURFACE;
    v.window_fill = SURFACE;
    v.extreme_bg_color = CONTROL;
    v.faint_bg_color = CONTROL;
    v.override_text_color = Some(TEXT);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_WEAK);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, STROKE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.bg_fill = CONTROL;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, STROKE);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.bg_fill = CONTROL_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.active.bg_fill = ACCENT.gamma_multiply(0.35);
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.window_stroke = Stroke::new(1.0, STROKE);
    v
}

fn text_styles() -> BTreeMap<TextStyle, FontId> {
    [
        (TextStyle::Body, FontId::proportional(BODY_PX)),
        (TextStyle::Button, FontId::proportional(BODY_PX)),
        (TextStyle::Heading, FontId::proportional(BODY_PX + 4.0)),
        (TextStyle::Small, FontId::proportional(BODY_PX - 2.0)),
        (TextStyle::Monospace, FontId::monospace(BODY_PX - 1.0)),
    ]
    .into_iter()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(channel: u8) -> f32 {
        let c = channel as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: Color32) -> f32 {
        0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (hi, lo) = (
            luminance(a).max(luminance(b)),
            luminance(a).min(luminance(b)),
        );
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn text_contrast_is_at_least_4_5_to_1() {
        let panel = panel_fill();
        let control = visuals().widgets.inactive.bg_fill;
        // Popup body, labels, status colors, and the accented Settings button.
        for (name, fg, bg) in [
            ("body on panel", TEXT, panel),
            ("weak label on panel", TEXT_WEAK, panel),
            ("body on control", TEXT, control),
            ("button text on accent", TEXT_ON_ACCENT, ACCENT),
            ("warning status on panel", WARNING, panel),
            ("danger status on panel", DANGER, panel),
        ] {
            let r = contrast(fg, bg);
            assert!(r >= 4.5, "{name}: contrast {r:.2} is below 4.5:1");
        }
    }
}
