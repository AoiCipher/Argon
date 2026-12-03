use super::{model_pointer_input_allowed, preview_size};

#[test]
fn camera_preview_resizes_to_sixteen_by_nine() {
    assert_eq!(
        preview_size(winit::dpi::PhysicalSize::new(800, 600)),
        winit::dpi::PhysicalSize::new(800, 450)
    );
    assert_eq!(
        preview_size(winit::dpi::PhysicalSize::new(640, 360)),
        winit::dpi::PhysicalSize::new(640, 360)
    );
    assert_eq!(
        preview_size(winit::dpi::PhysicalSize::new(100, 50)),
        winit::dpi::PhysicalSize::new(320, 180)
    );
}

#[test]
fn model_input_ignored_when_pointer_over_ui() {
    assert!(!model_pointer_input_allowed(true));
}

#[test]
fn model_input_allowed_over_model_area() {
    assert!(model_pointer_input_allowed(false));
}
