use std::error::Error;
use std::path::Path;

use crate::gpu::GpuInfo;
use crate::model::ModelScene;
use crate::renderer::GpuContext;
use crate::settings::Settings;

fn value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
}

pub(crate) fn render(
    settings: &Settings,
    args: &[String],
    gpus: &[GpuInfo],
    render_index: Option<usize>,
    model_path: Option<&str>,
) -> Result<(), Box<dyn Error>> {
    let width = value(args, "--width").unwrap_or("1920").parse::<u32>()?;
    let height = value(args, "--height").unwrap_or("1080").parse::<u32>()?;
    let zoom = value(args, "--zoom").unwrap_or("1").parse::<f32>()?;
    let dpi = value(args, "--dpi").unwrap_or("1").parse::<f32>()?;
    let texture_cap = match value(args, "--texture-cap") {
        Some(raw) => raw.parse::<u32>()?,
        None => settings.render.max_texture_size,
    };
    let out = value(args, "--out").unwrap_or("logs/headless-frame.png");
    let model = model_path.ok_or_else(|| std::io::Error::other("--headless needs a model"))?;
    if width == 0 || height == 0 || !dpi.is_finite() || dpi <= 0.0 {
        return Err("headless needs positive window size and DPI scale".into());
    }

    let px_width = (width as f32 * dpi).round().max(1.0) as u32;
    let px_height = (height as f32 * dpi).round().max(1.0) as u32;
    let ctx = pollster::block_on(GpuContext::new(render_index, gpus))?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("argon.headless.target"),
        size: wgpu::Extent3d {
            width: px_width,
            height: px_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let mut scene = ModelScene::new(&ctx, format, model, texture_cap, settings)?;
    scene.set_view(crate::view::clamp_zoom(zoom), (0.0, 0.0));
    scene.set_render_config(
        settings.render.max_texture_size,
        // One frame: apply the target now instead of waiting for the zoom debounce.
        0,
        settings.render.anisotropy,
        dpi,
    );
    let mut encoder = scene.encode(&ctx, &view, px_width, px_height, 1.0 / 60.0)?;

    let block_size = format
        .block_copy_size(None)
        .ok_or_else(|| std::io::Error::other("headless target format has no fixed block size"))?;
    let bytes_per_row = (px_width * block_size).div_ceil(256) * 256;
    let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("argon.headless.readback"),
        size: bytes_per_row as u64 * px_height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(px_height),
            },
        },
        wgpu::Extent3d {
            width: px_width,
            height: px_height,
            depth_or_array_layers: 1,
        },
    );
    ctx.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = tx.send(result);
    });
    ctx.device.poll(wgpu::PollType::wait_indefinitely())?;
    rx.recv()??;

    let (target_w, target_h) = scene.render_target_size();
    let mut pixels = Vec::with_capacity(px_width as usize * px_height as usize * 4);
    {
        let mapped = buffer.get_mapped_range(0..buffer.size());
        for row in mapped.chunks_exact(bytes_per_row as usize) {
            pixels.extend_from_slice(&row[..px_width as usize * 4]);
        }
    }
    buffer.unmap();
    let image = image::RgbaImage::from_raw(px_width, px_height, pixels)
        .ok_or_else(|| std::io::Error::other("headless readback has bad dimensions"))?;
    let path = Path::new(out);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    image.save(path)?;
    crate::cli!(
        "headless: window={width}x{height} dpi={dpi:.2} physical={px_width}x{px_height} zoom={zoom:.2} target={target_w}x{target_h} texture_cap={texture_cap} png={}",
        path.display()
    );
    Ok(())
}
