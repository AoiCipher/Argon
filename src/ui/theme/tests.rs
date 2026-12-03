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
