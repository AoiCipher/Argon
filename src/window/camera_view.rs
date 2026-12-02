use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::window::Window;

use crate::ort::CameraFrame;
use crate::renderer::{GpuContext, SurfaceTarget};

use super::camera_shader::CAMERA_SHADER;
use super::fps::FpsCounter;
pub(super) fn render_camera_window(
    ctx: &GpuContext,
    window: &Arc<Window>,
    target: &mut SurfaceTarget,
    view: &mut CameraView,
) -> Result<(), Box<dyn Error>> {
    view.upload(ctx);
    let frame = match target.acquire(ctx, window)? {
        Some(frame) => frame,
        None => return Ok(()),
    };
    let surface_view = frame
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    let (surface_w, surface_h) = (frame.texture.width(), frame.texture.height());
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("argon.camera-encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("argon.camera-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &surface_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.08,
                        g: 0.09,
                        b: 0.10,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        view.draw(ctx, &mut pass, surface_w, surface_h);
    }
    window.pre_present_notify();
    ctx.queue.submit([encoder.finish()]);
    frame.present();
    Ok(())
}

/// Minimal camera renderer: textured quad for the feed (aspect-preserving
/// letterbox via a shared fit uniform), instanced-quad landmark dots, and a
/// guide rectangle burned into the frame pixels showing where the face sits
/// / should sit.
pub(super) struct CameraView {
    pipeline: wgpu::RenderPipeline,
    dots_pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    dots_buffer: wgpu::Buffer,
    /// Letterbox NDC half-extents (2 f32), refreshed every draw so the image
    /// and dots follow window resizes together.
    fit_buffer: wgpu::Buffer,
    /// Pixels waiting to be uploaded on the next redraw.
    pending: Option<CameraFrame>,
    preview_interval: Duration,
    last_push: Option<Instant>,
    texture: Option<(wgpu::Texture, u32, u32)>,
    bind_group: Option<wgpu::BindGroup>,
    pub(super) frame_size: Option<(u32, u32)>,
    landmark_count: u32,
    pub ep_name: String,
    fps: FpsCounter,
    fps_label: Option<String>,
    fps_warning: bool,
    show_fps: bool,
    low_fps_threshold: u32,
    low_fps_warning: bool,
}

const MAX_LANDMARKS: u32 = 1024;

impl CameraView {
    pub(super) fn new(
        ctx: &GpuContext,
        format: wgpu::TextureFormat,
        preview_interval: Duration,
        show_fps: bool,
        low_fps_threshold: u32,
        low_fps_warning: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("argon.camera-shader"),
                source: wgpu::ShaderSource::Wgsl(CAMERA_SHADER.into()),
            });

        let bind_layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("argon.camera-bind-layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("argon.camera-pipeline-layout"),
                bind_group_layouts: &[Some(&bind_layout)],
                immediate_size: 0,
            });

        let make_pipeline =
            |entry_vertex: &str, entry_fragment: &str, layout: &wgpu::PipelineLayout| {
                ctx.device
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("argon.camera-pipeline"),
                        layout: Some(layout),
                        vertex: wgpu::VertexState {
                            module: &shader,
                            entry_point: Some(entry_vertex),
                            buffers: &[],
                            compilation_options: Default::default(),
                        },
                        fragment: Some(wgpu::FragmentState {
                            module: &shader,
                            entry_point: Some(entry_fragment),
                            targets: &[Some(wgpu::ColorTargetState {
                                format,
                                blend: None,
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                            compilation_options: Default::default(),
                        }),
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            ..Default::default()
                        },
                        depth_stencil: None,
                        multisample: Default::default(),
                        multiview_mask: None,
                        cache: None,
                    })
            };
        let pipeline = make_pipeline("vs_main", "fs_main", &pipeline_layout);
        let dots_pipeline = make_pipeline("vs_dot", "fs_dot", &pipeline_layout);

        let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("argon.camera-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let dots_buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("argon.camera-dots-buffer"),
            size: (MAX_LANDMARKS as u64) * 8,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fit_buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("argon.camera-fit-buffer"),
            size: 8,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Ok(Self {
            pipeline,
            dots_pipeline,
            sampler,
            dots_buffer,
            fit_buffer,
            pending: None,
            preview_interval,
            last_push: None,
            texture: None,
            bind_group: None,
            frame_size: None,
            landmark_count: 0,
            ep_name: String::new(),
            fps: FpsCounter::new(),
            fps_label: None,
            fps_warning: false,
            show_fps,
            low_fps_threshold,
            low_fps_warning,
        })
    }

    pub(super) fn push_frame(&mut self, frame: CameraFrame) -> bool {
        let now = Instant::now();
        if self
            .last_push
            .is_some_and(|last| now.saturating_duration_since(last) < self.preview_interval)
        {
            return false;
        }
        self.last_push = Some(now);
        self.pending = Some(frame);
        if self.show_fps {
            let fps = self.fps.frame(now);
            self.fps_warning = fps.is_some_and(|value| {
                super::fps::is_low(value, self.low_fps_threshold, self.low_fps_warning)
            });
            self.fps_label = fps.map(|value| format!("{value:>3} FPS"));
        }
        true
    }

    /// NDC half-extents so the frame fits inside the window (letterbox).
    fn fit(&self, surface_w: u32, surface_h: u32) -> [f32; 2] {
        let Some((fw, fh)) = self.frame_size else {
            return [1.0, 1.0];
        };
        let scale = (surface_w as f32 / fw as f32).min(surface_h as f32 / fh as f32);
        [
            (fw as f32 * scale / 2.0) / surface_w as f32 * 2.0,
            (fh as f32 * scale / 2.0) / surface_h as f32 * 2.0,
        ]
    }

    pub(super) fn upload(&mut self, ctx: &GpuContext) {
        let Some(frame) = self.pending.take() else {
            return;
        };
        let texture = match self.texture.as_ref() {
            Some((texture, width, height)) if *width == frame.width && *height == frame.height => {
                texture.clone()
            }
            _ => {
                let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("argon.camera-frame"),
                    size: wgpu::Extent3d {
                        width: frame.width,
                        height: frame.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                self.texture = Some((texture.clone(), frame.width, frame.height));
                texture
            }
        };
        let bytes_per_row = frame.width * 4;
        let mut data = frame.rgba;
        // The guide shows the user where to keep their face.
        let side = frame.width.min(frame.height) / 2;
        let x0 = (frame.width - side) / 2;
        let y0 = (frame.height - side) / 2;
        let x1 = x0 + side - 1;
        let y1 = y0 + side - 1;
        let put = |data: &mut [u8], px: u32, py: u32| {
            let i = py as usize * bytes_per_row as usize + px as usize * 4;
            if i + 4 <= data.len() {
                data[i..i + 4].copy_from_slice(&[255, 180, 0, 255]);
            }
        };
        for t in 0..2u32 {
            for px in x0..=x1 {
                put(&mut data, px, y0 + t);
                put(&mut data, px, y1.saturating_sub(t));
            }
            for py in y0..=y1 {
                put(&mut data, x0 + t, py);
                put(&mut data, x1.saturating_sub(t), py);
            }
        }
        if frame.landmarks.is_some() {
            draw_label_at(
                &mut data,
                frame.width,
                frame.height,
                "Stay on this box",
                0.0,
                x0,
                y0.saturating_sub(24),
            );
        }
        if self.show_fps
            && let Some(label) = &self.fps_label
        {
            let warning = self
                .fps_warning
                .then(super::fps::warning_intensity)
                .unwrap_or(0.0);
            draw_label(&mut data, frame.width, frame.height, label, warning);
        }
        ctx.queue.write_texture(
            texture.as_image_copy(),
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: frame.width,
                height: frame.height,
                depth_or_array_layers: 1,
            },
        );

        self.bind_group = Some(ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("argon.camera-bind"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.fit_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.dots_buffer.as_entire_binding(),
                },
            ],
        }));
        self.frame_size = Some((frame.width, frame.height));

        self.landmark_count = frame
            .landmarks
            .as_ref()
            .map(|points| (points.len() as u32).min(MAX_LANDMARKS))
            .unwrap_or(0);
        if let Some(points) = &frame.landmarks {
            let mut flat = Vec::with_capacity(points.len() * 2);
            for [x, y] in points.iter().take(MAX_LANDMARKS as usize) {
                flat.push(*x);
                flat.push(*y);
            }
            ctx.queue
                .write_buffer(&self.dots_buffer, 0, bytemuck_bytes(&flat));
        }
    }

    pub(super) fn draw(
        &mut self,
        ctx: &GpuContext,
        pass: &mut wgpu::RenderPass<'_>,
        surface_w: u32,
        surface_h: u32,
    ) {
        let fit = self.fit(surface_w, surface_h);
        ctx.queue
            .write_buffer(&self.fit_buffer, 0, bytemuck_bytes(&fit));
        if let Some(bind_group) = &self.bind_group {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);

            if self.landmark_count > 0 {
                pass.set_pipeline(&self.dots_pipeline);
                pass.set_bind_group(0, bind_group, &[]);
                pass.draw(0..6, 0..self.landmark_count);
            }
        }
    }
}

/// `bytemuck` without the dependency: f32 slice as bytes.
fn bytemuck_bytes(points: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(points.as_ptr().cast::<u8>(), points.len() * 4) }
}

/// 3x5 glyphs for the FPS readout, drawn into the frame like the guide so the
/// camera window needs no second text renderer.
const GLYPHS: &[(u8, [u8; 5])] = &[
    (b' ', [0; 5]),
    (b'0', [0b111, 0b101, 0b101, 0b101, 0b111]),
    (b'1', [0b010, 0b110, 0b010, 0b010, 0b111]),
    (b'2', [0b111, 0b001, 0b111, 0b100, 0b111]),
    (b'3', [0b111, 0b001, 0b111, 0b001, 0b111]),
    (b'4', [0b101, 0b101, 0b111, 0b001, 0b001]),
    (b'5', [0b111, 0b100, 0b111, 0b001, 0b111]),
    (b'6', [0b111, 0b100, 0b111, 0b101, 0b111]),
    (b'7', [0b111, 0b001, 0b010, 0b010, 0b010]),
    (b'8', [0b111, 0b101, 0b111, 0b101, 0b111]),
    (b'9', [0b111, 0b101, 0b111, 0b001, 0b111]),
    (b'F', [0b111, 0b100, 0b110, 0b100, 0b100]),
    (b'P', [0b110, 0b101, 0b110, 0b100, 0b100]),
    (b'S', [0b111, 0b100, 0b111, 0b001, 0b111]),
    (b'a', [0b000, 0b111, 0b001, 0b111, 0b111]),
    (b'b', [0b100, 0b100, 0b110, 0b101, 0b111]),
    (b'h', [0b100, 0b100, 0b110, 0b101, 0b101]),
    (b'i', [0b010, 0b000, 0b010, 0b010, 0b010]),
    (b'n', [0b000, 0b110, 0b101, 0b101, 0b101]),
    (b'o', [0b000, 0b111, 0b101, 0b101, 0b111]),
    (b's', [0b000, 0b111, 0b110, 0b001, 0b111]),
    (b't', [0b010, 0b111, 0b010, 0b010, 0b001]),
    (b'x', [0b000, 0b101, 0b010, 0b010, 0b101]),
    (b'y', [0b000, 0b101, 0b101, 0b111, 0b001]),
];

fn mix(from: u8, to: u8, weight: f32) -> u8 {
    (from as f32 + (to as f32 - from as f32) * weight) as u8
}

fn draw_label(data: &mut [u8], width: u32, height: u32, label: &str, warning: f32) {
    draw_label_at(data, width, height, label, warning, 8, 8);
}

fn draw_label_at(
    data: &mut [u8],
    width: u32,
    height: u32,
    label: &str,
    warning: f32,
    x0: u32,
    y0: u32,
) {
    const SCALE: u32 = 3;
    const PAD: u32 = 4;
    let text_w = (label.len() as u32 * 4).saturating_sub(1) * SCALE;
    let text_h = 5 * SCALE;
    let put = |data: &mut [u8], px: u32, py: u32, color: [u8; 4]| {
        if px >= width || py >= height {
            return;
        }
        let i = (py * width * 4 + px * 4) as usize;
        if i + 4 <= data.len() {
            data[i..i + 4].copy_from_slice(&color);
        }
    };
    for py in y0.saturating_sub(PAD)..=(y0 + text_h + PAD - 1).min(height.saturating_sub(1)) {
        for px in x0.saturating_sub(PAD)..=(x0 + text_w + PAD - 1).min(width.saturating_sub(1)) {
            put(data, px, py, [0x10, 0x14, 0x18, 255]);
        }
    }
    for (index, byte) in label.bytes().enumerate() {
        let Some((_, rows)) = GLYPHS.iter().find(|(glyph, _)| *glyph == byte) else {
            continue;
        };
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..3u32 {
                if (*bits & (1u8 << (2 - col))) == 0 {
                    continue;
                }
                for dy in 0..SCALE {
                    for dx in 0..SCALE {
                        put(
                            data,
                            x0 + index as u32 * 4 * SCALE + col * SCALE + dx,
                            y0 + row as u32 * SCALE + dy,
                            [
                                mix(0xe6, 0xff, warning),
                                mix(0xe9, 0x4d, warning),
                                mix(0xee, 0x4d, warning),
                                255,
                            ],
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_label_stays_inside_its_box() {
        const W: u32 = 64;
        let mut data = vec![0u8; (W * W * 4) as usize];
        draw_label(&mut data, W, W, " 24 FPS", 0.0);
        let text_w = (7 * 4 - 1) * 3;
        let changed_outside = data.chunks_exact(4).enumerate().any(|(i, pixel)| {
            let x = (i % W as usize) as u32;
            let y = (i / W as usize) as u32;
            let inside = (4..=8 + text_w + 3).contains(&x) && (4..=26).contains(&y);
            !inside && pixel.iter().any(|channel| *channel != 0)
        });
        assert!(!changed_outside);
        let lit = data
            .chunks_exact(4)
            .filter(|pixel| pixel[0] == 0xe6)
            .count();
        assert!(lit > 0, "no glyph pixels were drawn");
    }

    #[test]
    fn face_box_label_uses_known_glyphs() {
        for byte in "Stay on this box".bytes() {
            assert!(
                GLYPHS.iter().any(|(glyph, _)| *glyph == byte),
                "missing glyph for {byte:?}"
            );
        }
    }

    #[test]
    fn fps_label_turns_red_when_warning_is_on() {
        const W: u32 = 64;
        let mut data = vec![0u8; (W * W * 4) as usize];
        draw_label(&mut data, W, W, "  9 FPS", 1.0);
        assert!(
            data.chunks_exact(4)
                .any(|pixel| pixel == [0xff, 0x4d, 0x4d, 255])
        );
    }
}
