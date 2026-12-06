use std::error::Error;

use nokhwa::Camera;
use nokhwa::pixel_format::RgbAFormat;
use nokhwa::utils::{CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType};

use crate::config::CameraSetup;

fn dimension_distance(a: (u32, u32), b: (u32, u32)) -> u64 {
    a.0.abs_diff(b.0) as u64 + a.1.abs_diff(b.1) as u64
}

fn requested_format(config: &CameraSetup) -> Option<FrameFormat> {
    match config.format.trim().to_ascii_uppercase().as_str() {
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
    }
}

/// Supported modes, dropping rates too low for tracking. Logged at debug level.
fn supported_modes(camera: &mut Camera) -> Result<Vec<CameraFormat>, Box<dyn Error>> {
    let formats: Vec<CameraFormat> = camera
        .compatible_camera_formats()?
        .into_iter()
        .filter(|f| f.frame_rate() >= 10)
        .collect();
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
    Ok(formats)
}

/// Closest supported mode to the requested size. Resolution comes first
/// because a full-size frame costs CPU on every conversion.
fn closest_mode(
    formats: &[CameraFormat],
    config: &CameraSetup,
    requested: Option<FrameFormat>,
) -> Option<CameraFormat> {
    let fps = config.fps.max(1);
    formats.iter().copied().min_by_key(|f| {
        let distance = dimension_distance(
            (f.resolution().width(), f.resolution().height()),
            (config.width, config.height),
        );
        let format_mismatch = u8::from(requested.is_some_and(|want| want != f.format()));
        let fps_distance = f.frame_rate().abs_diff(fps);
        (distance, format_mismatch, fps_distance)
    })
}

/// Compare what the camera delivers without trusting its frame-rate readback.
fn same_mode(a: CameraFormat, b: CameraFormat) -> bool {
    a.format() == b.format()
        && a.resolution().width() == b.resolution().width()
        && a.resolution().height() == b.resolution().height()
}

fn open_with(index: &CameraIndex, kind: RequestedFormatType) -> Result<Camera, Box<dyn Error>> {
    Ok(Camera::new(
        index.clone(),
        RequestedFormat::new::<RgbAFormat>(kind),
    )?)
}

fn log_opened(camera: &Camera, config: &CameraSetup, selected: Option<CameraFormat>) {
    let delivered = camera.resolution();
    let delivered_format = camera.frame_format();
    let requested_label = if config.format.trim().is_empty() {
        "auto"
    } else {
        config.format.as_str()
    };
    let selected_label = selected.map_or_else(
        || "device default".to_string(),
        |f| {
            format!(
                "{}x{}@{}/{}",
                f.resolution().width(),
                f.resolution().height(),
                f.frame_rate(),
                f.format()
            )
        },
    );
    let applied = selected.is_none_or(|f| {
        f.resolution().width() == delivered.width()
            && f.resolution().height() == delivered.height()
            && f.format() == delivered_format
    });
    crate::diag!(
        "{} {}  used {}x{} {}  (requested {}x{} {})  selected {}  {}",
        crate::logging::tag::CAMERA,
        camera.info().human_name(),
        delivered.width(),
        delivered.height(),
        delivered_format,
        config.width,
        config.height,
        requested_label,
        selected_label,
        if applied { "applied" } else { "not applied" },
    );
}

/// Opens the camera at the requested index/size (from `Config`, never read here).
pub fn open_camera(config: CameraSetup) -> Result<Camera, Box<dyn Error>> {
    let index = CameraIndex::Index(config.index);
    let requested = requested_format(&config);
    let fps = config.fps.max(1);

    // MediaFoundation only applies a mode reliably when it is set before the
    // stream opens, so ask for the exact requested mode first.
    if let Some(format) = requested {
        let want = CameraFormat::new_from(config.width, config.height, format, fps);
        if let Ok(mut camera) = open_with(&index, RequestedFormatType::Exact(want)) {
            camera.open_stream()?;
            log_opened(&camera, &config, Some(want));
            return Ok(camera);
        }
    }

    let mut camera = open_with(&index, RequestedFormatType::None)?;
    let formats = supported_modes(&mut camera)?;
    let selected = closest_mode(&formats, &config, requested);
    if let Some(mode) = selected
        && !same_mode(camera.camera_format(), mode)
    {
        // The setter can fail silently on these cameras; reopen at the chosen
        // mode when it does, so the delivered format matches the selection.
        #[allow(deprecated)]
        let _ = camera.set_camera_format(mode);
        if !same_mode(camera.camera_format(), mode)
            && let Ok(exact) = open_with(&index, RequestedFormatType::Exact(mode))
        {
            camera = exact;
        }
    }

    camera.open_stream()?;
    log_opened(&camera, &config, selected);
    Ok(camera)
}

#[cfg(test)]
mod tests;
