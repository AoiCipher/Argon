use super::camera_view::CameraView;
use super::startup::{preselect_saved, selected_device_index, startup_model_path};
use crate::ort::CameraFrame;
use crate::renderer::GpuContext;
use crate::settings::LastCamera;
use crate::ui::DeviceList;

#[test]
fn startup_model_path_is_blank_optional_or_validated() {
    assert_eq!(startup_model_path(None, false).unwrap(), None);
    assert_eq!(startup_model_path(Some(""), true).unwrap(), None);
    let spaced = " sample  character /model.model3.json ";
    let missing = startup_model_path(Some(spaced), false).unwrap_err();
    assert_eq!(missing.to_string(), format!("model '{spaced}' not found"));
    assert_eq!(
        startup_model_path(Some(spaced), true).unwrap(),
        Some(spaced)
    );
}

#[test]
fn selected_device_position_resolves_to_actual_camera_index() {
    let devices = DeviceList {
        items: vec!["First".into(), "Second".into()],
        indexes: vec![3, 8],
        ..Default::default()
    };
    assert_eq!(selected_device_index(&devices, Some(1)), Some(8));
    assert_eq!(selected_device_index(&devices, Some(2)), None);
    assert_eq!(selected_device_index(&devices, None), None);
}

#[test]
fn preselect_saved_camera_matches_index_and_name() {
    let devices = DeviceList {
        items: vec!["USB Camera".into(), "Other".into()],
        indexes: vec![0, 1],
        ..Default::default()
    };
    // Saved index and name both present: preselect position 0.
    assert_eq!(
        preselect_saved(
            &LastCamera {
                index: Some(0),
                name: Some("USB Camera".into())
            },
            &devices
        ),
        Some(0)
    );
    // Index-only saved camera is a hint; preselect if present.
    assert_eq!(
        preselect_saved(
            &LastCamera {
                index: Some(1),
                name: None
            },
            &devices
        ),
        Some(1)
    );
    // Name no longer matches that index: do not silently pick another camera.
    assert_eq!(
        preselect_saved(
            &LastCamera {
                index: Some(0),
                name: Some("Old Webcam".into())
            },
            &devices
        ),
        None
    );
    // Saved index absent from the list: nothing preselected.
    assert_eq!(
        preselect_saved(
            &LastCamera {
                index: Some(9),
                name: None
            },
            &devices
        ),
        None
    );
    // Nothing saved: nothing preselected.
    assert_eq!(preselect_saved(&LastCamera::default(), &devices), None);
}

#[test]
#[ignore = "requires a headless wgpu adapter"]
fn camera_upload_accepts_unaligned_rows() {
    let ctx = pollster::block_on(GpuContext::new(None, &[])).unwrap();
    let errors = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut view = CameraView::new(
        &ctx,
        wgpu::TextureFormat::Rgba8Unorm,
        std::time::Duration::ZERO,
        false,
        40,
        true,
    )
    .unwrap();
    view.push_frame(CameraFrame {
        rgba: vec![0; 65 * 8 * 4],
        width: 65,
        height: 8,
        landmarks: None,
    });
    view.upload(&ctx);
    ctx.queue.submit([]);
    assert_eq!(view.frame_size, Some((65, 8)));
    assert!(pollster::block_on(errors.pop()).is_none());
}
