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
    assert!(pan.0 <= 1.0 + MODEL_MARGIN);
}

#[test]
fn zoom_clamp_uses_the_declared_bounds() {
    assert_eq!(clamp_zoom(-1.0), MIN_ZOOM);
    assert_eq!(clamp_zoom(MAX_ZOOM * 2.0), MAX_ZOOM);
    assert_eq!(clamp_zoom(MIN_ZOOM), MIN_ZOOM);
    assert_eq!(clamp_zoom(MAX_ZOOM), MAX_ZOOM);
    assert_eq!(clamp_zoom(DEFAULT_ZOOM), DEFAULT_ZOOM);
}

#[test]
fn pan_limit_grows_with_zoom_so_the_quad_can_reach_the_edge() {
    // At max zoom the drawn quad is MODEL_MARGIN * MAX_ZOOM beyond centre, so
    // the old fixed 2.0 limit stopped the drag before the head could be seen.
    let max = clamp_pan((f32::INFINITY, f32::INFINITY), MAX_ZOOM);
    let want = 1.0 + MODEL_MARGIN * MAX_ZOOM;
    assert!((max.0 - want).abs() < 1e-6);
    assert!((max.1 - want).abs() < 1e-6);

    let min = clamp_pan((f32::INFINITY, f32::INFINITY), MIN_ZOOM);
    let want = 1.0 + MODEL_MARGIN * MIN_ZOOM;
    assert!((min.0 - want).abs() < 1e-6);
}

#[test]
fn reset_returns_the_default_view() {
    assert_eq!(reset(), (DEFAULT_ZOOM, (0.0, 0.0)));
}

#[test]
fn target_size_follows_zoom_and_budget_1900x1080() {
    assert_eq!(target_render_size(1900, 1080, 1.0, 2160), (1900, 1080));
    assert_eq!(target_render_size(1900, 1080, 2.0, 2160), (3800, 2160));
    assert_eq!(target_render_size(1900, 1080, 4.0, 2160), (3800, 2160));
}

#[test]
fn target_size_follows_zoom_and_budget_1280x720() {
    assert_eq!(target_render_size(1280, 720, 1.0, 2160), (1280, 720));
    assert_eq!(target_render_size(1280, 720, 2.0, 2160), (2560, 1440));
    assert_eq!(target_render_size(1280, 720, 4.0, 2160), (3840, 2160));
}

#[test]
fn target_size_cap_keeps_aspect_ratio() {
    let (w, h) = target_render_size(1900, 1080, 4.0, 2160);
    assert!(h <= 2160);
    let aspect = 1900.0 / 1080.0;
    let got = w as f32 / h as f32;
    assert!((got - aspect).abs() < 0.15, "aspect drift too large: {got}");
}

#[test]
fn target_size_matches_window_aspect_at_every_zoom() {
    for (w, h, zoom) in [
        (900, 700, 1.01),
        (900, 700, 3.5),
        (1280, 720, 2.3),
        (1900, 1080, 2.0),
        (2560, 1080, 4.0),
    ] {
        let (tw, th) = target_render_size(w, h, zoom, 2160);
        let want = w as f32 / h as f32;
        let got = tw as f32 / th as f32;
        assert!(
            (got - want).abs() < 0.002,
            "{w}x{h} zoom {zoom}: target {tw}x{th} aspect {got}, window {want}"
        );
        assert!(tw >= w && th >= h, "target {tw}x{th} smaller than window");
    }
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
