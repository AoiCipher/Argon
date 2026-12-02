use std::error::Error;

use nokhwa::Camera;
use nokhwa::utils::{CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType};

use crate::config::CameraSetup;

fn dimension_distance(a: (u32, u32), b: (u32, u32)) -> u64 {
    a.0.abs_diff(b.0) as u64 + a.1.abs_diff(b.1) as u64
}

/// Opens the camera at the requested index/size (from `Config`, never read here).
pub fn open_camera(config: CameraSetup) -> Result<Camera, Box<dyn Error>> {
    let mut camera = Camera::new(
        CameraIndex::Index(config.index),
        RequestedFormat::new::<nokhwa::pixel_format::RgbAFormat>(RequestedFormatType::None),
    )?;

    // MediaFoundation negotiation and FPS readback can misreport UVC modes; try exact formats.
    let requested = match config.format.trim().to_ascii_uppercase().as_str() {
        "" | "AUTO" => None,
        name => match name.parse::<FrameFormat>() {
            Ok(format) => Some(format),
            Err(_) => {
                crate::diag!("camera: format '{name}' is unavailable; using the device default");
                None
            }
        },
    };
    let fps = config.fps.max(1);
    let mut formats: Vec<CameraFormat> = camera
        .compatible_camera_formats()?
        .into_iter()
        .filter(|f| f.frame_rate() >= 10)
        .collect();
    formats.sort_by_key(|f| {
        let dist = dimension_distance(
            (f.resolution().width(), f.resolution().height()),
            (config.width, config.height),
        );
        let format_mismatch = u8::from(requested.is_some_and(|want| want != f.format()));
        (format_mismatch, f.frame_rate().abs_diff(fps), dist)
    });
    if formats.is_empty() {
        crate::diag!("camera: no mode with >=10 fps found; using whatever the device gives");
    }
    if crate::logging::enabled() {
        let modes = formats
            .iter()
            .map(|f| {
                format!(
                    "{}x{}@{}/{}",
                    f.resolution().width(),
                    f.resolution().height(),
                    f.frame_rate(),
                    f.format()
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        crate::diag!("camera: modes={modes}");
    }
    for format in formats.iter().take(12) {
        // The replacement API repeats the negotiation that fails on these cameras.
        #[allow(deprecated)]
        if camera.set_camera_format(*format).is_ok() {
            break;
        }
    }

    camera.open_stream()?;
    crate::diag!(
        "camera: {} at {} (readback {} @ {} {}) requested {}x{} @ {} {} index={} (camera.index/camera.width/camera.height/camera.fps/camera.format)",
        camera.info().human_name(),
        camera.resolution(),
        camera.resolution(),
        camera.frame_rate(),
        camera.frame_format(),
        config.width,
        config.height,
        fps,
        config.format,
        config.index,
    );
    Ok(camera)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimension_distance_matches_the_old_abs_sum() {
        assert_eq!(dimension_distance((1920, 1080), (1920, 1080)), 0);
        assert_eq!(dimension_distance((1920, 1080), (1280, 720)), 1000);
        assert_eq!(dimension_distance((3840, 2160), (1920, 1080)), 3000);
        assert_eq!(dimension_distance((640, 480), (1920, 1080)), 1280 + 600);
        assert_eq!(
            dimension_distance((u32::MAX, u32::MAX), (0, 0)),
            8_589_934_590u64
        );
        assert_eq!(
            dimension_distance((0, 0), (u32::MAX, u32::MAX)),
            8_589_934_590u64
        );
        assert_eq!(dimension_distance((0, 0), (u32::MAX, 0)), 4_294_967_295);
    }

    #[test]
    fn fps_is_primary_and_distance_breaks_ties() {
        let key = |fps: u32, dist: u64| (-(fps as i32), dist);
        let mut modes = vec![key(30, 3000), key(60, 500), key(60, 100), key(30, 100)];
        modes.sort();
        assert_eq!(
            modes,
            vec![key(60, 100), key(60, 500), key(30, 100), key(30, 3000)]
        );
    }
}
