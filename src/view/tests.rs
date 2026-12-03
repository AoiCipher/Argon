use super::*;

#[test]
fn zoom_stays_in_range() {
    let mut z = 1.0;
    for _ in 0..100 {
        let (nz, _) = apply_zoom(z, 1.0, (0.0, 0.0), (0.0, 0.0));
        z = nz;
    }
    assert!(z <= MAX_ZOOM);
    let mut z = 1.0;
    for _ in 0..100 {
        let (nz, _) = apply_zoom(z, -1.0, (0.0, 0.0), (0.0, 0.0));
        z = nz;
    }
    assert!(z >= MIN_ZOOM);
}

#[test]
fn zoom_keeps_cursor_point_fixed() {
    // point under cursor stays under cursor
    let cursor = (0.3, -0.2);
    let pan = (0.0, 0.0);
    let zoom = 1.0;
    let (new_zoom, new_pan) = apply_zoom(zoom, 1.0, cursor, pan);
    // model point at cursor before: (cursor - pan)/zoom = cursor
    // after: (cursor - new_pan)/new_zoom should equal same model point (cursor)
    let model_before = ((cursor.0 - pan.0) / zoom, (cursor.1 - pan.1) / zoom);
    let model_after = (
        (cursor.0 - new_pan.0) / new_zoom,
        (cursor.1 - new_pan.1) / new_zoom,
    );
    assert!((model_before.0 - model_after.0).abs() < 1e-5);
    assert!((model_before.1 - model_after.1).abs() < 1e-5);
}

#[test]
fn pan_one_to_one_at_one_zoom() {
    let pan = apply_pan((0.0, 0.0), (0.5, -0.25), 1.0);
    assert!((pan.0 - 0.5).abs() < 1e-6);
    assert!((pan.1 + 0.25).abs() < 1e-6);
}

#[test]
fn pan_clamped() {
    let pan = apply_pan((0.0, 0.0), (10.0, 0.0), 1.0);
    assert!(pan.0 <= 2.0);
}

#[test]
fn target_size_at_one_x_is_the_window_and_never_the_cap() {
    assert_eq!(target_render_size(1920, 1080, 1.0, 8192), (1920, 1080));
    assert_eq!(target_render_size(1920, 1080, 1.0, 2048), (1920, 1080));
    assert_eq!(target_render_size(1920, 1080, 0.5, 8192), (1920, 1080));
}

#[test]
fn target_size_at_two_x_follows_zoom_and_cap() {
    assert_eq!(target_render_size(1920, 1080, 2.0, 8192), (4096, 2304));
    assert_eq!(target_render_size(1920, 1080, 2.0, 4096), (4096, 2304));
    assert_eq!(target_render_size(1920, 1080, 2.0, 2560), (2560, 1440));
    assert_eq!(target_render_size(1920, 1080, 2.0, 2048), (2048, 1152));
}

#[test]
fn target_size_at_four_x_follows_zoom_and_cap() {
    assert_eq!(target_render_size(1920, 1080, 4.0, 8192), (7936, 4352));
    assert_eq!(target_render_size(1920, 1080, 4.0, 4096), (4096, 2304));
    assert_eq!(target_render_size(1920, 1080, 4.0, 2048), (2048, 1152));
}

#[test]
fn target_size_is_clamped_to_the_cap() {
    for cap in [1024, 2048, 2560, 4096, 8192] {
        for zoom in [1.0, 2.0, 4.0] {
            let (w, h) = target_render_size(1920, 1080, zoom, cap);
            assert!(w <= cap, "width {w} exceeds cap {cap}");
            assert!(h <= cap, "height {h} exceeds cap {cap}");
        }
    }
}

#[test]
fn target_size_cap_keeps_aspect_ratio() {
    let (w, h) = target_render_size(1920, 1080, 2.0, 2048);
    let aspect = 1920.0 / 1080.0;
    let got = w as f32 / h as f32;
    assert!((got - aspect).abs() < 0.02, "aspect drift too large: {got}");
}

#[test]
fn target_size_changes_in_steps() {
    let (w, h) = target_render_size(1280, 720, 2.3, 8192);
    assert_eq!(w % 256, 0);
    assert_eq!(h % 256, 0);
}

#[test]
fn changing_the_cap_changes_the_target_without_a_restart() {
    let window = (1920, 1080);
    let mut state = RenderTargetState::new(0, window.0, window.1);
    let t0 = std::time::Instant::now();
    let big = target_render_size(window.0, window.1, 2.0, 4096);
    assert_eq!(state.update(big, window, t0), big);
    let small = target_render_size(window.0, window.1, 2.0, 2048);
    assert_ne!(big, small);
    assert_eq!(state.update(small, window, t0), small);
}

#[test]
fn render_target_debounce_reverts_immediately() {
    let mut state = RenderTargetState::new(150, 800, 600);
    let t0 = std::time::Instant::now();
    let desired = (1600, 1200);
    assert_eq!(state.update(desired, (800, 600), t0), (800, 600));
    assert_eq!(
        state.update(
            (800, 600),
            (800, 600),
            t0 + std::time::Duration::from_millis(10)
        ),
        (800, 600)
    );
    assert_eq!(state.applied(), (800, 600));
}

#[test]
fn render_target_debounce_applies_after_delay() {
    let mut state = RenderTargetState::new(150, 800, 600);
    let t0 = std::time::Instant::now();
    let desired = (1600, 1200);
    assert_eq!(state.update(desired, (800, 600), t0), (800, 600));
    assert_eq!(
        state.update(
            desired,
            (800, 600),
            t0 + std::time::Duration::from_millis(100)
        ),
        (800, 600)
    );
    assert_eq!(
        state.update(
            desired,
            (800, 600),
            t0 + std::time::Duration::from_millis(160)
        ),
        desired
    );
    assert_eq!(state.applied(), desired);
}

#[test]
fn render_target_shrinks_after_delay() {
    let mut state = RenderTargetState::new(150, 800, 600);
    let t0 = std::time::Instant::now();
    let big = (1600, 1200);
    assert_eq!(state.update(big, (800, 600), t0), (800, 600));
    assert_eq!(
        state.update(big, (800, 600), t0 + std::time::Duration::from_millis(160)),
        big
    );
    let small = (1200, 900);
    assert_eq!(
        state.update(
            small,
            (800, 600),
            t0 + std::time::Duration::from_millis(170)
        ),
        big
    );
    assert_eq!(
        state.update(
            small,
            (800, 600),
            t0 + std::time::Duration::from_millis(330)
        ),
        small
    );
}
