use std::{error::Error, sync::Arc};

use winit::{dpi::PhysicalSize, window::Window};

pub const BACKGROUND_COLOR: wgpu::Color = wgpu::Color {
    r: 0.08,
    g: 0.09,
    b: 0.10,
    a: 1.0,
};

/// Picks the surface format to render into: prefer the linear (non-sRGB) twin
/// of an offered sRGB format, then any non-sRGB format, then the first one.
fn preferred_surface_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    formats
        .iter()
        .copied()
        .find_map(|format| {
            let linear = format.remove_srgb_suffix();
            (linear != format && formats.contains(&linear)).then_some(linear)
        })
        .or_else(|| formats.iter().copied().find(|format| !format.is_srgb()))
        .or_else(|| formats.first().copied())
}

/// GPU resources shared by every window: one device, one queue.
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl GpuContext {
    /// `render_index` is the validated `--list-gpus` index for `gpu.render`
    /// (None = automatic). It is matched to a wgpu adapter by PCI ids, never by
    /// raw index, because wgpu, DXGI and DirectML order adapters differently.
    pub async fn new(
        render_index: Option<usize>,
        gpus: &[crate::gpu::GpuInfo],
    ) -> Result<Self, Box<dyn Error>> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            // Skip the GL backend, which is not used for presentation.
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });

        let adapters = instance.enumerate_adapters(wgpu::Backends::PRIMARY).await;
        let mut picked: Option<wgpu::Adapter> = None;
        if let Some(index) = render_index {
            let infos: Vec<_> = adapters.iter().map(|a| a.get_info()).collect();
            match crate::gpu::find_wgpu_match(gpus, index, &infos) {
                Ok(matched) => {
                    crate::diag!(
                        "{} on gpu {index} ({}) via gpu.render",
                        crate::logging::tag::DEBUG_RENDER,
                        infos[matched].name
                    );
                    picked = Some(adapters[matched].clone());
                }
                Err(reason) => {
                    crate::diag!(
                        "{} gpu.render={index} not usable: {reason}; using the automatic choice",
                        crate::logging::tag::WARN_RENDER
                    );
                }
            }
        }
        let adapter = if let Some(adapter) = picked {
            adapter
        } else {
            for (index, adapter) in adapters.iter().enumerate() {
                let info = adapter.get_info();
                crate::diag!(
                    "{} gpu #{}: {} ({:?}, {:?})",
                    crate::logging::tag::DEBUG_RENDER,
                    index,
                    info.name,
                    info.backend,
                    info.device_type
                );
            }
            instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    force_fallback_adapter: false,
                    compatible_surface: None,
                })
                .await?
        };
        // The render device is the one the character is drawn with; name it so a
        // wrong pick is visible instead of guessed at.
        let info = adapter.get_info();
        crate::diag!(
            "{} using {} ({:?}, {:?})",
            crate::logging::tag::DEBUG_RENDER,
            info.name,
            info.backend,
            info.device_type
        );
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("argon.device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            })
            .await?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }
}

/// Per-window swapchain: the surface and its current configuration.
pub struct SurfaceTarget {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

impl SurfaceTarget {
    pub fn new(ctx: &GpuContext, window: &Arc<Window>) -> Result<Self, Box<dyn Error>> {
        let size = window.inner_size();
        let surface = ctx.instance.create_surface(window.clone())?;
        let mut config = surface
            .get_default_config(&ctx.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| std::io::Error::other("WGPU surface is unsupported"))?;
        let capabilities = surface.get_capabilities(&ctx.adapter);
        config.format = preferred_surface_format(&capabilities.formats)
            .ok_or_else(|| std::io::Error::other("WGPU surface has no compatible format"))?;
        config.desired_maximum_frame_latency = 2;
        surface.configure(&ctx.device, &config);
        Ok(Self { surface, config })
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    pub fn resize(&mut self, ctx: &GpuContext, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&ctx.device, &self.config);
    }

    /// Acquire the next frame, reconfiguring after resize or surface loss.
    /// `None` means skip this frame (a redraw was requested instead).
    pub fn acquire(
        &mut self,
        ctx: &GpuContext,
        window: &Window,
    ) -> Result<Option<wgpu::SurfaceTexture>, Box<dyn Error>> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => Ok(Some(frame)),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                Ok(None)
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&ctx.device, &self.config);
                window.request_redraw();
                Ok(None)
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                Err(std::io::Error::other("failed to acquire WGPU surface texture").into())
            }
        }
    }
}
