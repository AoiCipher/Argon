use super::*;

#[test]
fn fps_label_stays_inside_its_box() {
    const W: u32 = 64;
    let mut data = vec![0u8; (W * W * 4) as usize];
    draw_label(&mut data, W, W, " 24 FPS", 0.0);
    let text_w = (7 * 4 - 1) * 3;
    let changed_outside = data
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .any(|(i, pixel)| {
            let x = (i % W as usize) as u32;
            let y = (i / W as usize) as u32;
            let inside = (4..=8 + text_w + 3).contains(&x) && (4..=26).contains(&y);
            !inside && pixel.iter().any(|channel| *channel != 0)
        });
    assert!(!changed_outside);
    let lit = data
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] == 0xe6)
        .count();
    assert!(lit > 0, "no glyph pixels were drawn");
}

#[test]
fn face_box_label_uses_known_glyphs() {
    for byte in "Stay on this box".bytes() {
        assert!(
            GLYPHS.iter().any(|(glyph, _)| *glyph == byte),
            "missing glyph for {byte:?}"
        );
    }
}

#[test]
fn fps_label_turns_red_when_warning_is_on() {
    const W: u32 = 64;
    let mut data = vec![0u8; (W * W * 4) as usize];
    draw_label(&mut data, W, W, "  9 FPS", 1.0);
    assert!(data.as_chunks::<4>().0.contains(&[0xff, 0x4d, 0x4d, 255]));
}
