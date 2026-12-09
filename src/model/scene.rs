use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use ayagami::file::ParsedModel;
use ayagami::meta::Model3;
use ayagami_render::{ModelRenderer, RenderColorspace, RenderOptions};
use glam::f32::{Affine2, vec2};
use glam::u32::uvec2;

use crate::logging::{Trace, now_ms};
use crate::renderer::{BACKGROUND_COLOR, GpuContext};
use wgpu::util::DeviceExt;

use super::ayagami_host::ParamHost;
use super::blink::{BlinkState, BlinkTiming};
use super::bundle::ModelBundle;
use super::effects::{EffectDebug, EffectModes};
use super::physics::PhysicsBridge;
use super::pipeline::drive_effects;
use super::texture::texture_for_upload;
use super::tracking::{SystemClock, TrackingBinding, TrackingFrame, TrackingGate, TrackingSample};
use super::vowel::MouthShapeState;

/// Resolves a model3.json reference relative to the json's directory,
/// appending `extension` when the reference (or its given extension) is missing.
fn resolve_reference(dir: &Path, reference: &str, extension: &str) -> PathBuf {
    let path = dir.join(reference);
    if path.exists() {
        return path;
    }
    let mut with_extension = path.clone().into_os_string();
    with_extension.push(format!(".{extension}"));
    PathBuf::from(with_extension)
}

/// Apply one expression parameter to this frame's scratch value.
fn expression_value(current: f32, value: f32, blend: &str, min: f32, max: f32) -> Option<f32> {
    let value = if blend.eq_ignore_ascii_case("Add") {
        current + value
    } else if blend.eq_ignore_ascii_case("Multiply") {
        current * value
    } else {
        value
    };
    value.is_finite().then(|| value.clamp(min, max))
}

/// Parameters from every active expression, in activation order. Later files
/// only write the parameters they name; earlier values stay for everything else.
fn expression_params(
    expressions: &BTreeMap<String, Vec<(u32, f32, String)>>,
    active: &[String],
) -> Vec<(u32, f32, String)> {
    active
        .iter()
        .filter_map(|file| expressions.get(file))
        .flatten()
        .cloned()
        .collect()
}

pub(crate) fn toggle_expression(active: &mut Vec<String>, file: &str) {
    if let Some(position) = active.iter().position(|active| active == file) {
        active.remove(position);
    } else {
        active.push(file.to_owned());
    }
}

struct RenderTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
}

/// A loaded Live2D model with all its GPU resources uploaded, ready to draw
/// into any window surface that matches `format`.
pub struct ModelScene {
    renderer: ModelRenderer<ParsedModel, Arc<ParsedModel>>,
    background: Option<crate::background::Background>,
    background_pipeline: wgpu::RenderPipeline,
    background_bgl: wgpu::BindGroupLayout,
    video_pipeline: wgpu::RenderPipeline,
    video_bgl: wgpu::BindGroupLayout,
    view_zoom: f32,
    view_pan: (f32, f32),
    render_max_height: u32,
    render_anisotropy: u16,
    dpi_scale: f32,
    logged_size: Option<(u32, u32, u32)>,
    render_target: crate::view::RenderTargetState,
    render_tex: Option<RenderTarget>,
    host: ParamHost,
    binding: TrackingBinding,
    tracking: TrackingGate,
    tracking_active: bool,
    tracking_metrics: bool,
    metrics_elapsed: f32,
    jitter: crate::ort::jitter::JitterMeter,
    /// Debug-only three-layer probe for mouth and gaze channels.
    tracking_probe: bool,
    probe_elapsed: f32,
    probe_mouth_uid: Option<u32>,
    probe_gaze_uid: Option<u32>,
    probe_eye_y_uid: Option<u32>,
    probe_angle_uid: Option<u32>,
    motion_trace: Trace,
    param_trace: Trace,
    blink: BlinkState,
    mouth_shape: MouthShapeState,
    effect_modes: EffectModes,
    effect_debug: EffectDebug,
    physics: Option<PhysicsBridge>,
    /// Parameters currently keyed by an active expression; effects skip these.
    active_keys: HashSet<u32>,
    expressions: BTreeMap<String, Vec<(u32, f32, String)>>,
    active_expressions: Vec<String>,
    format: wgpu::TextureFormat,
    colorspace: RenderColorspace,
}

impl ModelScene {
    pub(crate) fn new(
        ctx: &GpuContext,
        format: wgpu::TextureFormat,
        path: impl AsRef<Path>,
        max_texture_dim: u32,
        settings: &crate::settings::Settings,
    ) -> Result<Self, Box<dyn Error>> {
        let path = path.as_ref();
        let id = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or("unknown");
        match Self::load(ctx, format, path, max_texture_dim, settings) {
            Ok((scene, textures)) => {
                crate::diag!(
                    "{} loaded id={id} path={} textures={textures} texture cpu",
                    crate::logging::tag::DEBUG_MODEL,
                    path.display()
                );
                Ok(scene)
            }
            Err(error) => {
                crate::diag!(
                    "{} load failed id={id} path={} error={error}",
                    crate::logging::tag::WARN_MODEL,
                    path.display()
                );
                Err(error)
            }
        }
    }

    fn load(
        ctx: &GpuContext,
        format: wgpu::TextureFormat,
        path: &Path,
        max_texture_dim: u32,
        settings: &crate::settings::Settings,
    ) -> Result<(Self, usize), Box<dyn Error>> {
        let debug = settings.debug;
        let dir = path.parent().unwrap_or(Path::new("."));
        let model3: Model3 = serde_json::from_str(&std::fs::read_to_string(path)?)?;

        let mut bundle = ModelBundle::load(path);
        bundle.infer_body = settings.tracking.infer_body;
        crate::diag!(
            "{} bundle mappings={} inputs={} groups={} hotkeys={} motions={} motion_keyed={} physics_settings={} physics_outputs={} warnings={}",
            crate::logging::tag::DEBUG_MODEL,
            bundle.parameters.len(),
            bundle.input_names.len(),
            bundle.groups.len(),
            bundle.hotkeys.len(),
            bundle.motions.len(),
            bundle.motion_keyed_params.len(),
            bundle.physics3.setting_count,
            bundle.physics3.output_ids.len(),
            bundle.warnings.len()
        );
        for warning in &bundle.warnings {
            crate::diag!("{} {warning}", crate::logging::tag::WARN_MODEL);
        }
        crate::diag!(
            "{} default-mapping {}",
            crate::logging::tag::DEBUG_MODEL,
            if bundle.parameters.is_empty() {
                "active"
            } else {
                "inactive (character sidecar)"
            }
        );
        if debug {
            bundle.dump();
        }
        let effect_modes = EffectModes::from_settings(settings);

        let moc_path = resolve_reference(dir, &model3.file_references.moc, "moc3");
        let mut moc_file = std::fs::File::open(&moc_path)?;
        let model = Arc::new(ParsedModel::load(&mut moc_file)?);

        let mut textures = Vec::with_capacity(model3.file_references.textures.len());
        for reference in &model3.file_references.textures {
            let texture_path = resolve_reference(dir, reference, "png");
            textures.push(texture_for_upload(
                &std::fs::read(&texture_path)?,
                max_texture_dim,
            )?);
        }
        let texture_count = textures.len();
        let texture_refs: Vec<&[u8]> = textures.iter().map(Vec::as_slice).collect();

        let mut renderer = ModelRenderer::new(ctx.device.clone(), ctx.queue.clone())?;
        renderer.load_model(model.clone(), &texture_refs)?;

        let background_bgl = bg_layout(&ctx.device, 1, "argon.bg.bgl");
        let background_pipeline =
            bg_pipeline(&ctx.device, format, &background_bgl, "argon.bg", BG_SHADER);
        let video_bgl = bg_layout(&ctx.device, 3, "argon.bg.video.bgl");
        let video_pipeline = bg_pipeline(
            &ctx.device,
            format,
            &video_bgl,
            "argon.bg.video",
            VIDEO_BG_SHADER,
        );

        let mut host = ParamHost::new(renderer.params());
        crate::diag!(
            "{} params={}",
            crate::logging::tag::DEBUG_MODEL,
            host.registry().len()
        );

        let binding = TrackingBinding::new(&bundle, host.registry());
        let probe_mouth_uid =
            binding.output_for_input(TrackingFrame::input_index("MouthOpen").unwrap());
        let probe_gaze_uid =
            binding.output_for_input(TrackingFrame::input_index("EyeRightX").unwrap());
        let probe_eye_y_uid =
            binding.output_for_input(TrackingFrame::input_index("EyeRightY").unwrap());
        let probe_angle_uid =
            binding.output_for_input(TrackingFrame::input_index("FaceAngleX").unwrap());
        crate::diag!(
            "{} mappings={} warnings={}",
            crate::logging::tag::DEBUG_TRACK,
            binding.active_count(),
            binding.warnings().len()
        );
        for warning in binding.warnings() {
            crate::diag!("{} {warning}", crate::logging::tag::WARN_TRACK);
        }
        if debug {
            binding.dump(host.registry());
        }

        let mut blink = BlinkState::new(&bundle, host.registry());
        blink.set_timing(BlinkTiming::from_millis(
            settings.effects.blink_duration_ms,
            settings.effects.blink_interval_min_ms,
            settings.effects.blink_interval_max_ms,
        ));
        let mut mouth_shape = MouthShapeState::new(
            binding.output_for_input(TrackingFrame::input_index("MouthOpen").unwrap()),
            binding.output_for_input(TrackingFrame::input_index("MouthSmile").unwrap()),
        );
        mouth_shape.parse(&settings.effects.mouth_shape);
        if !mouth_shape.available() {
            crate::diag!(
                "{} mouth-shape model has no mouth parameters; controls disabled",
                crate::logging::tag::WARN_MODEL
            );
        }
        let targets: Vec<&str> = blink
            .targets()
            .iter()
            .filter_map(|&uid| host.registry().get(uid).map(|meta| meta.id.as_str()))
            .collect();
        crate::diag!(
            "{} blink targets={} ids={}",
            crate::logging::tag::DEBUG_EFFECT,
            blink.targets().len(),
            targets.join(",")
        );

        let physics = PhysicsBridge::new(&model, host.registry(), &bundle, &host);
        if let Some(bridge) = &physics {
            crate::diag!(
                "{} physics engaged options={} rotation_boost={} inputs={} outputs={} warnings={}",
                crate::logging::tag::DEBUG_MODEL,
                PhysicsBridge::options_label(),
                bridge.rotation_boost(),
                bridge.input_key_count(),
                bridge.output_key_count(),
                bridge.warnings().len()
            );
            for warning in bridge.warnings() {
                crate::diag!("{} {warning}", crate::logging::tag::WARN_MODEL);
            }
        } else {
            crate::diag!(
                "{} physics not engaged (disabled or missing physics3)",
                crate::logging::tag::DEBUG_MODEL
            );
        }

        let expressions: BTreeMap<String, Vec<(u32, f32, String)>> = bundle
            .expressions
            .iter()
            .map(|expression| {
                let params = expression
                    .params
                    .iter()
                    .filter_map(|param| {
                        host.registry()
                            .uid_of(&param.id)
                            .map(|uid| (uid, param.value, param.blend.clone()))
                    })
                    .collect();
                (expression.file.clone(), params)
            })
            .collect();

        host.begin_frame();
        host.write_all(renderer.driver());

        // Request shader sRGB encoding only when the surface will not encode it.
        let colorspace = if format.is_srgb() {
            RenderColorspace::Linear
        } else {
            RenderColorspace::SRgb
        };

        Ok((
            Self {
                renderer,
                background: None,
                background_pipeline,
                background_bgl,
                video_pipeline,
                video_bgl,
                view_zoom: 1.0,
                view_pan: (0.0, 0.0),
                render_max_height: settings.render.max_render_height,
                render_anisotropy: settings.render.anisotropy.clamp(1, 16) as u16,
                dpi_scale: 1.0,
                logged_size: None,
                render_target: crate::view::RenderTargetState::new(
                    settings.render.resize_debounce_ms,
                    1,
                    1,
                ),
                render_tex: None,
                host,
                binding,
                tracking: TrackingGate::with_durations(
                    SystemClock,
                    std::time::Duration::from_millis(settings.tracking.stale_ms),
                    std::time::Duration::from_millis(settings.tracking.ramp_in_ms),
                    std::time::Duration::from_millis(settings.tracking.ramp_out_ms),
                ),
                tracking_active: false,
                tracking_metrics: false,
                metrics_elapsed: 0.0,
                jitter: crate::ort::jitter::JitterMeter::default(),
                tracking_probe: debug && settings.debug_settings.tracking_probe,
                probe_elapsed: 0.0,
                probe_mouth_uid,
                probe_gaze_uid,
                probe_eye_y_uid,
                probe_angle_uid,
                motion_trace: Trace::from_env(debug, "ARGON_MOTION_TRACE"),
                param_trace: Trace::from_env(debug, "ARGON_PARAM_TRACE"),
                blink,
                mouth_shape,
                effect_modes,
                effect_debug: EffectDebug::default(),
                physics,
                active_keys: HashSet::new(),
                expressions,
                active_expressions: Vec::new(),
                format,
                colorspace,
            },
            texture_count,
        ))
    }

    /// Model-to-clip transform for a given viewport size. Ayagami renders the
    /// canvas into [-1,1] and flips Y internally (ayagami-render renderer.rs:959),
    /// so this is the renderer demo's letterbox fit; MODEL_MARGIN leaves a
    /// small margin and is shared with the pan clamp.
    fn transform(width: u32, height: u32) -> Result<Affine2, Box<dyn Error>> {
        if width == 0 || height == 0 {
            return Err(std::io::Error::other("viewport size is zero").into());
        }
        let aspect = if width > height {
            vec2(height as f32 / width as f32, 1.0)
        } else {
            vec2(1.0, width as f32 / height as f32)
        };
        Ok(Affine2::from_scale(crate::view::MODEL_MARGIN * aspect))
    }

    /// Record one frame (model drive + mask passes + draw) into a new encoder
    /// for a viewport of `width`x`height`. The caller submits and presents.
    pub fn encode(
        &mut self,
        ctx: &GpuContext,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        dt: f32,
    ) -> Result<wgpu::CommandEncoder, Box<dyn Error>> {
        let base_transform = Self::transform(width, height)?;
        let transform =
            glam::f32::Affine2::from_translation(glam::f32::vec2(self.view_pan.0, self.view_pan.1))
                * glam::f32::Affine2::from_scale(glam::f32::vec2(self.view_zoom, self.view_zoom))
                * base_transform;

        let tracking = self.tracking.step(dt);
        if self.tracking_metrics {
            self.metrics_elapsed += dt;
            if self.metrics_elapsed >= 2.0 {
                self.metrics_elapsed = 0.0;
                let sample = self.tracking.sample();
                if let Some(sample) = sample {
                    self.jitter
                        .push(sample.sequence, sample.raw, sample.filtered);
                    if self.jitter.report_due()
                        && let Some(line) = self.jitter.report()
                    {
                        crate::diag!("{} {line}", crate::logging::tag::DEBUG_TRACK);
                    }
                }
                let age_ms = sample
                    .map(|sample| {
                        Instant::now()
                            .saturating_duration_since(sample.timestamp)
                            .as_millis()
                    })
                    .unwrap_or(0);
                let gates = sample.map_or(Default::default(), |sample| sample.gate_stats);
                crate::diag!(
                    "{} tracking-metrics active={} weight={:.2} age_ms={} sequence={} solve_us={} eye_ratio={:.3} gate_epoch={} accepted={} held={} rejected={} rejected_presence={} rejected_area={} rejected_eye_ratio={} rejected_head_speed={} rejected_channel_jump={} presence_min={:.3} presence_mean={:.3} channels={:?}",
                    crate::logging::tag::DEBUG_TRACK,
                    tracking.active,
                    tracking.weight,
                    age_ms,
                    sample.map_or(0, |sample| sample.sequence),
                    sample.map_or(0, |sample| sample.solve_us),
                    sample.map_or(0.0, |sample| sample.eye_ratio),
                    gates.epoch,
                    gates.accepted,
                    gates.held,
                    gates.rejected_frames,
                    gates.rejected_presence,
                    gates.rejected_area,
                    gates.rejected_eye_ratio,
                    gates.rejected_head_speed,
                    gates.rejected_channel_jump,
                    gates.presence_min,
                    gates.presence_mean,
                    tracking.frame.values()
                );
            }
        }
        if tracking.active != self.tracking_active {
            self.tracking_active = tracking.active;
            crate::diag!(
                "{} active={} weight={:.2}",
                crate::logging::tag::DEBUG_TRACK,
                tracking.active,
                tracking.weight
            );
        }
        let expression = expression_params(&self.expressions, &self.active_expressions);
        self.active_keys.clear();
        for (uid, _, _) in &expression {
            self.active_keys.insert(*uid);
        }
        drive_effects(
            &mut self.host,
            &self.binding,
            &tracking,
            &mut self.blink,
            &mut self.mouth_shape,
            &self.active_keys,
            dt,
            self.effect_modes,
            self.effect_modes.debug().then_some(&mut self.effect_debug),
        );
        for (uid, value, blend) in expression {
            let Some(meta) = self.host.registry().get(uid).cloned() else {
                continue;
            };
            if let Some(value) =
                expression_value(self.host.get(uid), value, &blend, meta.min, meta.max)
            {
                self.host.set_scratch(uid, value);
            }
        }
        let driver = self.renderer.driver();
        if let Some(physics) = &mut self.physics {
            self.host.write_except(driver, physics.output_uids());
            physics.apply(&mut self.host, driver, dt);
        } else {
            self.host.write_all(driver);
        }

        if self.motion_trace.enabled() {
            let sample = self.tracking.sample();
            let values = tracking.frame.values();
            let solved = values[6];
            let applied = self.probe_angle_uid.map_or(0.0, |uid| self.host.get(uid));
            let eye = values[4];
            let eye_applied = self.probe_gaze_uid.map_or(0.0, |uid| self.host.get(uid));
            let eye_y = values[5];
            let eye_y_applied = self.probe_eye_y_uid.map_or(0.0, |uid| self.host.get(uid));
            self.motion_trace.line(format_args!(
                "{} seq={} solve={} solved={solved:.5} param={applied:.5} eye={eye:.5} eye_param={eye_applied:.5} eye_y={eye_y:.5} eye_y_param={eye_y_applied:.5}",
                now_ms(),
                sample.map_or(0, |sample| sample.sequence),
                sample.map_or(0, |sample| sample.solve_us),
            ));
        }
        if self.param_trace.enabled() {
            let sample = self.tracking.sample();
            let mut line = format!(
                "{} seq={}",
                now_ms(),
                sample.map_or(0, |sample| sample.sequence)
            );
            for meta in self.host.registry().iter() {
                line.push_str(&format!(" {}={:.6}", meta.id, self.host.get(meta.uid)));
            }
            self.param_trace.line(format_args!("{line}"));
        }

        if self.tracking_probe {
            self.probe_elapsed += dt;
            if self.probe_elapsed >= 0.5 {
                self.probe_elapsed = 0.0;
                let sample = self.tracking.sample();
                let raw = sample.map_or([0.0; 12], |sample| sample.raw);
                let solved = tracking.frame.values();
                let mouth = TrackingFrame::input_index("MouthOpen").unwrap();
                let gaze = TrackingFrame::input_index("EyeRightX").unwrap();
                let mouth_param = self.probe_mouth_uid.map_or(0.0, |uid| self.host.get(uid));
                let gaze_param = self.probe_gaze_uid.map_or(0.0, |uid| self.host.get(uid));
                crate::diag!(
                    "{} probe MouthOpen raw={:.3} solved={:.3} param={:.3}",
                    crate::logging::tag::DEBUG_TRACK,
                    raw[mouth],
                    solved[mouth],
                    mouth_param
                );
                crate::diag!(
                    "{} probe EyeRightX raw={:.3} solved={:.3} param={:.3}",
                    crate::logging::tag::DEBUG_TRACK,
                    raw[gaze],
                    solved[gaze],
                    gaze_param
                );
            }
        }

        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("argon.encoder"),
            });

        let desired =
            crate::view::target_render_size(width, height, self.view_zoom, self.render_max_height);
        let applied =
            self.render_target
                .update(desired, (width, height), std::time::Instant::now());
        let (rw, rh) = applied;
        let size_key = (width, height, self.dpi_scale.to_bits());
        if crate::logging::enabled() && self.logged_size != Some(size_key) {
            self.logged_size = Some(size_key);
            crate::diag!(
                "{} window={width}x{height} dpi={:.2} zoom={:.2} target={rw}x{rh} sampler=linear/linear/linear aniso={} msaa=1",
                crate::logging::tag::DEBUG_RENDER,
                self.dpi_scale,
                self.view_zoom,
                self.render_anisotropy
            );
        }
        if applied == (width, height) {
            self.render_tex = None;
        } else {
            self.ensure_render_target(ctx, applied);
        }

        self.renderer.prepare(
            &mut encoder,
            &RenderOptions {
                transform,
                mask_dimensions: uvec2(rw, rh),
                colorspace: self.colorspace,
            },
        );

        if let Some(bg) = &mut self.background {
            bg.update(ctx, dt);
        }
        let bg_sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("argon.bg.sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: self.render_anisotropy,
            ..Default::default()
        });
        let scene_bg = self.background.as_ref().map(|bg| {
            let (tw, th) = bg.dimensions();
            // Encode to sRGB here when the surface does not do it on write,
            // matching the model's colorspace handling. Fit to the window aspect;
            // the target maps onto the window 1:1.
            let encode_srgb = (self.colorspace == RenderColorspace::SRgb) as u8 as f32;
            let uniform_data: [f32; 8] = [
                width as f32,
                height as f32,
                tw as f32,
                th as f32,
                encode_srgb,
                0.0,
                0.0,
                0.0,
            ];
            let mut bytes = Vec::with_capacity(32);
            for value in uniform_data {
                bytes.extend_from_slice(&value.to_ne_bytes());
            }
            let uniform = ctx
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("argon.bg.uniform"),
                    contents: &bytes,
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            match bg.binding() {
                crate::background::Binding::Rgba(view) => {
                    let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("argon.bg.bg"),
                        layout: &self.background_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&bg_sampler),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: uniform.as_entire_binding(),
                            },
                        ],
                    });
                    (bind_group, false)
                }
                crate::background::Binding::Yuv([y, u, v]) => {
                    let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("argon.bg.video.bg"),
                        layout: &self.video_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(y),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(u),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(v),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::Sampler(&bg_sampler),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: uniform.as_entire_binding(),
                            },
                        ],
                    });
                    (bind_group, true)
                }
            }
        });

        let target_view = self.render_tex.as_ref().map(|t| &t.view).unwrap_or(view);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("argon.model-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(BACKGROUND_COLOR),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some((bind_group, video)) = &scene_bg {
                pass.set_pipeline(if *video {
                    &self.video_pipeline
                } else {
                    &self.background_pipeline
                });
                pass.set_bind_group(0, bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
            self.renderer.render(&mut pass, self.format);
        }

        if let Some(rt) = self.render_tex.as_ref() {
            // The render target already holds display-encoded pixels, so the
            // blit must pass them through without a second encode. Map 1:1.
            let uniform_data: [f32; 8] = [
                width as f32,
                height as f32,
                rw as f32,
                rh as f32,
                0.0,
                1.0,
                0.0,
                0.0,
            ];
            let mut bytes = Vec::with_capacity(32);
            for value in uniform_data {
                bytes.extend_from_slice(&value.to_ne_bytes());
            }
            let uniform = ctx
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("argon.blit.uniform"),
                    contents: &bytes,
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            let blit_sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("argon.blit.sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            });
            let blit_bg = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("argon.blit.bg"),
                layout: &self.background_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&rt.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&blit_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("argon.blit-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(BACKGROUND_COLOR),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.background_pipeline);
            pass.set_bind_group(0, &blit_bg, &[]);
            pass.draw(0..3, 0..1);
        }

        Ok(encoder)
    }

    /// Set the active expressions by sidecar file name, keeping their order.
    pub(crate) fn set_expressions(&mut self, files: &[String]) {
        self.active_expressions = files
            .iter()
            .filter(|file| self.expressions.contains_key(file.as_str()))
            .cloned()
            .collect();
    }

    pub(crate) fn set_tracking(&mut self, sample: Option<TrackingSample>) {
        self.tracking.set(sample);
    }

    pub(crate) fn set_view(&mut self, zoom: f32, pan: (f32, f32)) {
        self.view_zoom = zoom;
        self.view_pan = pan;
    }

    pub(crate) fn set_render_config(
        &mut self,
        max_render_height: u32,
        resize_debounce_ms: u64,
        anisotropy: u32,
        dpi_scale: f32,
    ) {
        self.render_max_height = max_render_height.max(1);
        self.render_anisotropy = anisotropy.clamp(1, 16) as u16;
        self.dpi_scale = dpi_scale;
        self.render_target.set_debounce_ms(resize_debounce_ms);
    }

    pub(crate) fn render_target_size(&self) -> (u32, u32) {
        self.render_tex
            .as_ref()
            .map_or_else(|| self.render_target.applied(), |target| target.size)
    }

    fn ensure_render_target(&mut self, ctx: &GpuContext, size: (u32, u32)) {
        if self.render_tex.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("argon.render-target"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.render_tex = Some(RenderTarget {
            _texture: texture,
            view,
            size,
        });
    }

    pub(crate) fn set_background(&mut self, ctx: &crate::renderer::GpuContext, path: &str) {
        if path.is_empty() {
            self.background = None;
            return;
        }
        let p = std::path::Path::new(path);
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let result = if matches!(ext.as_str(), "png" | "jpeg" | "jpg") {
            crate::background::Background::load_image(ctx, p)
        } else if ext == "mp4" {
            crate::background::Background::load_video(ctx, p)
        } else {
            Err("unsupported".into())
        };
        if let Ok(bg) = result {
            self.background = Some(bg);
        } else {
            self.background = None;
        }
    }

    pub(crate) fn clear_background(&mut self) {
        self.background = None;
    }

    /// Enable periodic tracking debug metrics.
    pub fn enable_tracking_metrics(&mut self) {
        self.tracking_metrics = true;
        crate::diag!(
            "{} tracking metrics enabled",
            crate::logging::tag::DEBUG_TRACK
        );
    }
}

#[cfg(test)]
mod tests;

/// Bind group layout for a background draw: `textures` sampled textures, a
/// sampler, then the 32-byte size/flags uniform.
fn bg_layout(device: &wgpu::Device, textures: u32, label: &str) -> wgpu::BindGroupLayout {
    let mut entries: Vec<wgpu::BindGroupLayoutEntry> = (0..textures)
        .map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        })
        .collect();
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: textures,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    });
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: textures + 1,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: Some(std::num::NonZeroU64::new(32).unwrap()),
        },
        count: None,
    });
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

fn bg_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    bgl: &wgpu::BindGroupLayout,
    label: &str,
    source: &str,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(bgl)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// Shared vertex stage and window-fit helper for the background shaders.
macro_rules! bg_vertex {
    () => {
        r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var uvs = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(2.0, 1.0),
        vec2<f32>(0.0, -1.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(positions[i], 0.0, 1.0);
    out.uv = uvs[i];
    return out;
}

// Cover the window with the source, cropping overflow so edges never sample
// past the source and smear its border row or column. `fill` skips this.
fn fitted_uv(uv: vec2<f32>, sizes: vec4<f32>, fill: f32) -> vec2<f32> {
    if (fill > 0.5) {
        return uv;
    }
    let window_aspect = sizes.x / sizes.y;
    let tex_aspect = sizes.z / sizes.w;
    var scale = vec2<f32>(1.0, 1.0);
    if (window_aspect > tex_aspect) {
        scale.y = window_aspect / tex_aspect;
    } else {
        scale.x = tex_aspect / window_aspect;
    }
    return (uv - vec2<f32>(0.5, 0.5)) / scale + vec2<f32>(0.5, 0.5);
}
"#
    };
}

/// Video path: the decoder's YUV planes go up unchanged, and the GPU does the
/// chroma upsample and the YUV to RGB conversion in the shader.
const VIDEO_BG_SHADER: &str = concat!(
    r#"
struct BgUniform {
    sizes: vec4<f32>,
    flags: vec4<f32>,
};

@group(0) @binding(0) var tex_y: texture_2d<f32>;
@group(0) @binding(1) var tex_u: texture_2d<f32>;
@group(0) @binding(2) var tex_v: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var<uniform> params: BgUniform;
"#,
    bg_vertex!(),
    r#"
fn srgb_decode(rgb: vec3<f32>) -> vec3<f32> {
    let cutoff = rgb <= vec3<f32>(0.04045);
    let lower = rgb / vec3<f32>(12.92);
    let higher = pow((rgb + vec3<f32>(0.055)) / vec3<f32>(1.055), vec3<f32>(2.4));
    return select(higher, lower, cutoff);
}

fn srgb_encode(rgb: vec3<f32>) -> vec3<f32> {
    let cutoff = rgb < vec3<f32>(0.0031308);
    let lower = rgb * vec3<f32>(12.92);
    let higher = vec3<f32>(1.055) * pow(rgb, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(higher, lower, cutoff);
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let uv = fitted_uv(in.uv, params.sizes, params.flags.y);
    let y = textureSample(tex_y, samp, uv).r;
    let u = textureSample(tex_u, samp, uv).r;
    let v = textureSample(tex_v, samp, uv).r;
    // Full-range BT.601 conversion from the sampled YUV planes.
    let y8 = y * 255.0;
    let u8 = u * 255.0 - 128.0;
    let v8 = v * 255.0 - 128.0;
    let rgb = vec3<f32>(
        y8 + 1.402 * v8,
        y8 - 0.344136 * u8 - 0.714136 * v8,
        y8 + 1.772 * u8,
    ) / 255.0;
    let linear = srgb_decode(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
    if (params.flags.x > 0.5) {
        return vec4<f32>(srgb_encode(linear), 1.0);
    }
    return vec4<f32>(linear, 1.0);
}
"#
);

const BG_SHADER: &str = concat!(
    r#"
struct BgUniform {
    sizes: vec4<f32>,
    // x = encode_srgb, y = fill (1 = map target 1:1, 0 = cover with source)
    flags: vec4<f32>,
};

@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> params: BgUniform;
"#,
    bg_vertex!(),
    r#"
// Same transfer curve as the model shader (ayagami shader.wgsl), so the
// background lands in the display's sRGB space when the target is not sRGB.
fn srgb_encode(rgb: vec3<f32>) -> vec3<f32> {
    let cutoff = rgb < vec3<f32>(0.0031308);
    let lower = rgb * vec3<f32>(12.92);
    let higher = vec3<f32>(1.055) * pow(rgb, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(higher, lower, cutoff);
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let uv = fitted_uv(in.uv, params.sizes, params.flags.y);
    let color = textureSample(tex, samp, uv);
    if (params.flags.x > 0.5) {
        return vec4<f32>(srgb_encode(color.rgb), color.a);
    }
    return color;
}
"#
);
