//! Background image/video handling for the model window.

mod cache;

use std::path::Path;

pub struct BackgroundImage {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
}

pub enum Background {
    Image(BackgroundImage),
    Video(Box<VideoPlayer>),
}

/// What the background pass samples: one RGBA texture, or the three YUV planes.
pub enum Binding<'a> {
    Rgba(&'a wgpu::TextureView),
    Yuv([&'a wgpu::TextureView; 3]),
}

impl Background {
    pub fn load_image(ctx: &crate::renderer::GpuContext, path: &Path) -> Result<Self, String> {
        let img = image::ImageReader::open(path)
            .map_err(|e| e.to_string())?
            .with_guessed_format()
            .map_err(|e| e.to_string())?
            .decode()
            .map_err(|e| e.to_string())?;
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        crate::diag!(
            "render: background image decode on CPU (reason: encoded files decode before upload) path={} size={w}x{h}",
            path.display()
        );
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("argon.background"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba.as_raw(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&Default::default());
        Ok(Background::Image(BackgroundImage {
            texture,
            view,
            width: w,
            height: h,
        }))
    }

    pub fn load_video(ctx: &crate::renderer::GpuContext, path: &Path) -> Result<Self, String> {
        // One-time 720p copy: software decode of a large source is over the CPU
        // budget, so playback reads a smaller re-encode when one can be built.
        let playback_path = cache::resolve(path);
        let mut player = VideoPlayer::new(&playback_path)?;
        player.open_decode(ctx)?;
        player.decode_one(ctx);
        if !player.has_frame() {
            return Err("no video frame decoded".into());
        }
        Ok(Background::Video(Box::new(player)))
    }

    pub fn binding(&self) -> Binding<'_> {
        match self {
            Background::Image(i) => Binding::Rgba(&i.view),
            Background::Video(v) => v.binding(),
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Background::Image(i) => (i.width, i.height),
            Background::Video(v) => (v.width, v.height),
        }
    }

    pub fn update(&mut self, ctx: &crate::renderer::GpuContext, dt: f32) {
        if let Background::Video(v) = self {
            v.update(ctx, dt);
        }
    }
}

pub fn is_supported_image(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("png") | Some("jpeg") | Some("jpg")
    )
}

use std::fs::File;
use std::io::BufReader;

pub struct VideoPlayer {
    path: std::path::PathBuf,
    demuxer: Option<Box<dyn oxideav::core::Demuxer>>,
    stream_index: usize,
    decoder: Option<oxideav::StreamDecoder>,
    accumulator: f32,
    frame_duration: f32,
    width: u32,
    height: u32,
    texture: Option<Box<VideoTexture>>,
    eof: bool,
}

/// Decoded video on the GPU. YUV planes are upsampled and converted in the
/// background shader; the RGBA arm is the fallback for other pixel formats.
#[allow(clippy::large_enum_variant)] // always stored boxed
enum VideoTexture {
    Rgba {
        _texture: wgpu::Texture,
        view: wgpu::TextureView,
        size: (u32, u32),
    },
    Yuv {
        _textures: [wgpu::Texture; 3],
        views: [wgpu::TextureView; 3],
        size: (u32, u32),
    },
}

impl VideoTexture {
    fn rgba(ctx: &crate::renderer::GpuContext, w: u32, h: u32) -> Self {
        let texture = video_texture(
            ctx,
            "argon.bg.video",
            w,
            h,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        let view = texture.create_view(&Default::default());
        Self::Rgba {
            _texture: texture,
            view,
            size: (w, h),
        }
    }

    fn yuv(ctx: &crate::renderer::GpuContext, w: u32, h: u32) -> Self {
        let (cw, ch) = plane_size(1, w, h);
        let y = video_texture(ctx, "argon.bg.video.y", w, h, wgpu::TextureFormat::R8Unorm);
        let u = video_texture(
            ctx,
            "argon.bg.video.u",
            cw,
            ch,
            wgpu::TextureFormat::R8Unorm,
        );
        let v = video_texture(
            ctx,
            "argon.bg.video.v",
            cw,
            ch,
            wgpu::TextureFormat::R8Unorm,
        );
        let views = [
            y.create_view(&Default::default()),
            u.create_view(&Default::default()),
            v.create_view(&Default::default()),
        ];
        Self::Yuv {
            _textures: [y, u, v],
            views,
            size: (w, h),
        }
    }

    fn size(&self) -> (u32, u32) {
        match self {
            Self::Rgba { size, .. } | Self::Yuv { size, .. } => *size,
        }
    }
}

fn video_texture(
    ctx: &crate::renderer::GpuContext,
    label: &str,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// Y and the half-size U/V planes.
fn plane_size(index: usize, w: u32, h: u32) -> (u32, u32) {
    if index == 0 {
        (w, h)
    } else {
        (w.div_ceil(2), h.div_ceil(2))
    }
}

impl VideoPlayer {
    pub fn new(path: &std::path::Path) -> Result<Self, String> {
        Ok(Self {
            path: path.to_path_buf(),
            demuxer: None,
            stream_index: 0,
            decoder: None,
            accumulator: 0.0,
            frame_duration: 1.0 / 30.0,
            width: 0,
            height: 0,
            texture: None,
            eof: false,
        })
    }

    pub fn open_decode(&mut self, ctx: &crate::renderer::GpuContext) -> Result<(), String> {
        let _ = ctx;
        let file = File::open(&self.path).map_err(|e| e.to_string())?;
        let reader = BufReader::new(file);
        let input: Box<dyn oxideav::core::ReadSeek> = Box::new(reader);
        let mut runtime = oxideav::RuntimeContext::new();
        oxideav_meta::register_all(&mut runtime);
        let demuxer =
            oxideav_mp4::demux::open(input, &runtime.codecs).map_err(|e| e.to_string())?;
        let vstream = demuxer
            .streams()
            .iter()
            .find(|s| s.params.codec_id.as_str() == "h264")
            .ok_or_else(|| "no h264 stream".to_string())?
            .clone();
        self.stream_index = vstream.index as usize;
        let decoder =
            oxideav::StreamDecoder::open(&runtime, &vstream.params).map_err(|e| e.to_string())?;
        // The decoder and demuxer keep what they need; the registry is not stored.
        self.demuxer = Some(demuxer);
        self.decoder = Some(decoder);
        self.eof = false;
        crate::diag!(
            "video: opened {} (decode=cpu/oxideav, color=gpu-yuv-planes when YUV420P)",
            self.path.display()
        );
        Ok(())
    }

    pub fn update(&mut self, ctx: &crate::renderer::GpuContext, dt: f32) {
        self.accumulator += dt;
        while self.accumulator >= self.frame_duration {
            self.accumulator -= self.frame_duration;
            self.decode_one(ctx);
        }
    }

    pub fn decode_one(&mut self, ctx: &crate::renderer::GpuContext) {
        if self.demuxer.is_none() && self.open_decode(ctx).is_err() {
            return;
        }
        loop {
            if self.eof {
                self.eof = false;
                // Loop by seeking the open file; reopening it every pass costs a
                // file open and decoder setup for no reason.
                let seeked =
                    self.demuxer.as_mut().is_some_and(|demuxer| {
                        demuxer.seek_to(self.stream_index as u32, 0).is_ok()
                    }) && self
                        .decoder
                        .as_mut()
                        .is_some_and(|decoder| decoder.reset().is_ok());
                if seeked {
                    continue;
                }
                self.demuxer = None;
                self.decoder = None;
                if self.open_decode(ctx).is_err() {
                    return;
                }
                continue;
            }
            let pkt = match self.demuxer.as_mut().unwrap().next_packet() {
                Ok(p) => p,
                Err(oxideav::core::Error::Eof) => {
                    self.eof = true;
                    continue;
                }
                Err(_) => {
                    self.eof = true;
                    continue;
                }
            };
            if pkt.stream_index as usize != self.stream_index {
                continue;
            }
            if self.decoder.as_mut().unwrap().send_packet(&pkt).is_err() {
                continue;
            }
            match self.decoder.as_mut().unwrap().receive_frame() {
                Ok(oxideav::core::Frame::Video(v)) => {
                    let p = self.decoder.as_ref().unwrap().stream_params();
                    let w = p.width.unwrap_or(self.width.max(1));
                    let h = p.height.unwrap_or(self.height.max(1));
                    let format = p.pixel_format;
                    self.width = w;
                    self.height = h;
                    if matches!(
                        format,
                        Some(oxideav::core::PixelFormat::Yuv420P)
                            | Some(oxideav::core::PixelFormat::YuvJ420P)
                    ) {
                        let first = self.texture.is_none();
                        self.upload_yuv(ctx, &v, w, h);
                        if first {
                            crate::diag!(
                                "video: using GPU YUV-plane upload/conversion for {}x{}",
                                w,
                                h
                            );
                        }
                    } else {
                        // shortcut: 8-bit 4:2:0 goes to the GPU as planes; other
                        // formats pay one CPU conversion per frame.
                        let first = self.texture.is_none();
                        let rgba = yuv420_to_rgba(&v, w, h);
                        self.upload_rgba(ctx, &rgba, w, h);
                        if first {
                            crate::diag!(
                                "video: color conversion on CPU (reason: {:?} is not YUV420P) for {}x{}",
                                format,
                                w,
                                h
                            );
                        }
                    }
                    return;
                }
                Ok(_) => continue,
                Err(oxideav::core::Error::NeedMore) => continue,
                Err(oxideav::core::Error::Eof) => {
                    self.eof = true;
                    continue;
                }
                Err(_) => {
                    self.eof = true;
                    continue;
                }
            }
        }
    }

    fn has_frame(&self) -> bool {
        self.texture.is_some()
    }

    fn binding(&self) -> Binding<'_> {
        match self
            .texture
            .as_deref()
            .expect("a video frame exists before it is drawn")
        {
            VideoTexture::Rgba { view, .. } => Binding::Rgba(view),
            VideoTexture::Yuv { views, .. } => Binding::Yuv([&views[0], &views[1], &views[2]]),
        }
    }

    fn upload_yuv(
        &mut self,
        ctx: &crate::renderer::GpuContext,
        frame: &oxideav::core::VideoFrame,
        w: u32,
        h: u32,
    ) {
        let planes = frame.image_planes();
        if planes.len() < 3 {
            return;
        }
        let same = self
            .texture
            .as_deref()
            .is_some_and(|t| t.size() == (w, h) && matches!(t, VideoTexture::Yuv { .. }));
        if !same {
            self.texture = Some(Box::new(VideoTexture::yuv(ctx, w, h)));
        }
        let Some(VideoTexture::Yuv { _textures, .. }) = self.texture.as_deref() else {
            return;
        };
        for (index, plane) in planes.iter().take(3).enumerate() {
            let (pw, ph) = plane_size(index, w, h);
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &_textures[index],
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &plane.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(plane.stride as u32),
                    rows_per_image: Some(ph),
                },
                wgpu::Extent3d {
                    width: pw,
                    height: ph,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    fn upload_rgba(&mut self, ctx: &crate::renderer::GpuContext, rgba: &[u8], w: u32, h: u32) {
        let same = self
            .texture
            .as_deref()
            .is_some_and(|t| t.size() == (w, h) && matches!(t, VideoTexture::Rgba { .. }));
        if !same {
            self.texture = Some(Box::new(VideoTexture::rgba(ctx, w, h)));
        }
        let Some(VideoTexture::Rgba { _texture, .. }) = self.texture.as_deref() else {
            return;
        };
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: _texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    }
}

fn yuv420_to_rgba(frame: &oxideav::core::VideoFrame, w: u32, h: u32) -> Vec<u8> {
    let y_plane = &frame.planes[0];
    let u_plane = &frame.planes[1];
    let v_plane = &frame.planes[2];
    let y_stride = y_plane.stride;
    let u_stride = u_plane.stride;
    let v_stride = v_plane.stride;
    let mut out = vec![0u8; (w * h * 4) as usize];
    for row in 0..h {
        for col in 0..w {
            let yi = (row as usize) * y_stride + (col as usize);
            let ui = (row as usize / 2) * u_stride + (col as usize / 2);
            let vi = (row as usize / 2) * v_stride + (col as usize / 2);
            let y = y_plane.data.get(yi).copied().unwrap_or(0) as f32;
            let u = u_plane.data.get(ui).copied().unwrap_or(128) as f32 - 128.0;
            let v = v_plane.data.get(vi).copied().unwrap_or(128) as f32 - 128.0;
            let r = (y + 1.402 * v).clamp(0.0, 255.0) as u8;
            let g = (y - 0.344136 * u - 0.714136 * v).clamp(0.0, 255.0) as u8;
            let b = (y + 1.772 * u).clamp(0.0, 255.0) as u8;
            let idx = ((row * w + col) * 4) as usize;
            out[idx] = r;
            out[idx + 1] = g;
            out[idx + 2] = b;
            out[idx + 3] = 255;
        }
    }
    out
}

#[cfg(test)]
mod tests;
