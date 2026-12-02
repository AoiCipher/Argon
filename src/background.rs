//! Background image/video handling for the model window.

use std::path::Path;

pub struct BackgroundImage {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
}

pub enum Background {
    Image(BackgroundImage),
    Video(VideoPlayer),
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
        let mut player = VideoPlayer::new(path)?;
        player.open_decode(ctx)?;
        player.decode_one(ctx);
        if player.view.is_none() {
            return Err("no video frame decoded".into());
        }
        Ok(Background::Video(player))
    }

    pub fn view(&self) -> &wgpu::TextureView {
        match self {
            Background::Image(i) => &i.view,
            Background::Video(v) => v.view.as_ref().unwrap(),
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
    texture: Option<wgpu::Texture>,
    view: Option<wgpu::TextureView>,
    eof: bool,
    current: Option<(u32, u32, Vec<u8>)>,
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
            view: None,
            eof: false,
            current: None,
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
        // store runtime? We'll keep decoder and demuxer; codec registry not needed later.
        self.demuxer = Some(demuxer);
        self.decoder = Some(decoder);
        self.eof = false;
        // store runtime in a leak? We'll just drop; decoder already has what it needs.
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
        if self.demuxer.is_none() {
            if self.open_decode(ctx).is_err() {
                return;
            }
        }
        loop {
            if self.eof {
                // reopen
                self.demuxer = None;
                self.decoder = None;
                self.eof = false;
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
                    let rgba = yuv420_to_rgba(&v, w, h);
                    self.width = w;
                    self.height = h;
                    self.current = Some((w, h, rgba));
                    self.upload(ctx);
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

    fn upload(&mut self, ctx: &crate::renderer::GpuContext) {
        let Some((w, h, rgba)) = &self.current else {
            return;
        };
        let w = *w;
        let h = *h;
        let need_new = self
            .texture
            .as_ref()
            .map(|t| t.width() != w || t.height() != h)
            .unwrap_or(true);
        if need_new {
            let tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("argon.bg.video"),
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
            self.view = Some(tex.create_view(&Default::default()));
            self.texture = Some(tex);
        }
        if let Some(tex) = &self.texture {
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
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
}

fn yuv420_to_rgba(frame: &oxideav::core::VideoFrame, w: u32, h: u32) -> Vec<u8> {
    // frame.planes: Y, U, V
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
