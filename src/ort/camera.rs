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
                crate::diag!(
                    "{} format '{name}' is unavailable; using the device default",
                    crate::logging::tag::WARN_CAMERA
                );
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
        crate::diag!(
            "{} no mode with >=10 fps found; using whatever the device gives",
            crate::logging::tag::WARN_CAMERA
        );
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
        crate::diag!("{} modes={modes}", crate::logging::tag::DEBUG_CAMERA);
    }
    for format in formats.iter().take(12) {
        // The replacement API repeats the negotiation that fails on these cameras.
        #[allow(deprecated)]
        if camera.set_camera_format(*format).is_ok() {
            break;
        }
    }

    camera.open_stream()?;
    let delivered = camera.resolution();
    let requested_label = if config.format.trim().is_empty() {
        "auto"
    } else {
        config.format.as_str()
    };
    let applied = delivered.width() == config.width
        && delivered.height() == config.height
        && requested.is_none_or(|want| want == camera.frame_format());
    crate::diag!(
        "{} {}  {}x{} {}  (requested {}x{} {}: {})  capture {} fps, frame conversion cpu-rgba",
        crate::logging::tag::CAMERA,
        camera.info().human_name(),
        delivered.width(),
        delivered.height(),
        camera.frame_format(),
        config.width,
        config.height,
        requested_label,
        if applied { "applied" } else { "not applied" },
        camera.frame_rate(),
    );
    Ok(camera)
}

#[cfg(test)]
mod tests;
