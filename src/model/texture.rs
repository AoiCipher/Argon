use std::error::Error;
use std::io::Cursor;

// Downscale oversized atlases to reduce upload memory at preview resolution.

/// Averages 2x2 blocks once, returning a new buffer at half resolution.
/// Edges are clamped (slightly biased on odd dimensions; atlases are power of two).
pub(super) fn halve_rgba(rgba: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    let new_width = (width / 2).max(1);
    let new_height = (height / 2).max(1);
    let mut out = vec![0u8; new_width as usize * new_height as usize * 4];
    for y in 0..new_height {
        for x in 0..new_width {
            let x0 = (x * 2).min(width - 1);
            let y0 = (y * 2).min(height - 1);
            let x1 = (x * 2 + 1).min(width - 1);
            let y1 = (y * 2 + 1).min(height - 1);
            let dst = &mut out[((y as usize * new_width as usize) + x as usize) * 4..][..4];
            for channel in 0..4 {
                let sum = rgba[((y0 as usize * width as usize) + x0 as usize) * 4 + channel] as u32
                    + rgba[((y0 as usize * width as usize) + x1 as usize) * 4 + channel] as u32
                    + rgba[((y1 as usize * width as usize) + x0 as usize) * 4 + channel] as u32
                    + rgba[((y1 as usize * width as usize) + x1 as usize) * 4 + channel] as u32;
                dst[channel] = (sum / 4) as u8;
            }
        }
    }
    (out, new_width, new_height)
}

/// Box-filter downscale to at most `cap` per dimension; `None` if no downscale
/// is needed (avoids a needless full copy of the source pixels).
pub(super) fn downscale_to_cap(
    rgba: &[u8],
    width: u32,
    height: u32,
    cap: u32,
) -> Option<(Vec<u8>, u32, u32)> {
    let cap = cap.max(1);
    if width <= cap && height <= cap {
        return None;
    }
    let mut current = halve_rgba(rgba, width, height);
    while current.1 > cap || current.2 > cap {
        current = halve_rgba(&current.0, current.1, current.2);
    }
    Some(current)
}

/// Returns the bytes to hand to Ayagami's texture loader: the original encoded
/// image when it fits under `cap`, otherwise a re-encoded PNG of the
/// downscaled pixels (the renderer's loader takes encoded bytes, not raw RGBA).
pub(super) fn texture_for_upload(bytes: &[u8], cap: u32) -> Result<Vec<u8>, Box<dyn Error>> {
    let img = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .decode()?;
    let Some((rgba, width, height)) =
        downscale_to_cap(&img.to_rgba8(), img.width(), img.height(), cap)
    else {
        return Ok(bytes.to_vec());
    };
    let mut png = Vec::new();
    image::RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| std::io::Error::other("downscaled texture has bad dimensions"))?
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok(png)
}
