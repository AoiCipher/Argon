use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow},
    window::{Window, WindowId},
};

use crate::diag;
use crate::model::{ModelScene, TrackingSample};
use crate::ort::{CameraFrame, service::State};
use crate::renderer::{BACKGROUND_COLOR, SurfaceTarget};

use super::camera_view::render_camera_window;
use super::events::{UserEvent, WindowKind};
use super::manager::{Content, WindowManager, WindowState};
use super::startup::{preselect_saved, startup_model_path};

/// Longest step handed to time-based effects, so a stalled frame cannot make
/// blink or physics jump.
const MAX_FRAME_DT: f32 = 0.1;
/// Wake often enough to catch global key presses even when Argon is idle.
const GLOBAL_KEY_POLL: Duration = Duration::from_millis(50);
/// Convert a configured frame rate into the interval used by the event loop.
fn frame_interval(fps: u32) -> Duration {
    Duration::from_nanos(1_000_000_000 / u64::from(fps.max(1)))
}

/// Camera previews stay 16:9 and never shrink below 320x180.
fn model_pointer_input_allowed(over_ui: bool) -> bool {
    !over_ui
}

fn preview_size(size: winit::dpi::PhysicalSize<u32>) -> winit::dpi::PhysicalSize<u32> {
    let width = size.width.max(320);
    winit::dpi::PhysicalSize::new(width, width * 9 / 16)
}

impl WindowManager {
    fn frame_interval_for(&self) -> Duration {
        let fps = if matches!(self.camera.status().state, State::Running { .. }) {
            self.settings.settings.performance.render_fps
        } else {
            self.settings.settings.performance.idle_render_fps
        };
        frame_interval(fps)
    }

    /// Input may request redraws at any time; only the scheduled slot presents.
    fn due_for_frame(&mut self) -> bool {
        let now = Instant::now();
        let interval = self.frame_interval_for();
        let next = self.next_frame.get_or_insert(now);
        if self.frame_requested || now >= *next {
            self.frame_requested = false;
            self.next_frame = Some(now + interval);
            true
        } else {
            false
        }
    }
}

impl ApplicationHandler<UserEvent> for WindowManager {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.main_id.is_some() {
            return;
        }
        let Some(spec) = self.main.take() else {
            return;
        };

        event_loop.set_control_flow(ControlFlow::Wait);
        let attributes = Window::default_attributes()
            .with_title(&spec.title)
            .with_inner_size(LogicalSize::new(spec.size.0, spec.size.1));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                diag!("failed to create window: {error}");
                event_loop.exit();
                return;
            }
        };

        let target = match SurfaceTarget::new(&self.ctx, &window) {
            Ok(target) => target,
            Err(error) => {
                diag!("failed to create main window surface: {error}");
                event_loop.exit();
                return;
            }
        };
        let path = spec.model_path.as_deref();
        self.refresh_models();
        let active_id = path.map(|path| {
            self.model_entries
                .iter()
                .find(|entry| entry.path == std::path::Path::new(path))
                .map(|entry| entry.id.clone())
                .unwrap_or_else(|| {
                    std::path::Path::new(path)
                        .parent()
                        .and_then(std::path::Path::file_name)
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "model".into())
                })
        });
        let mut scene = startup_model_path(
            path,
            path.is_some_and(|path| std::path::Path::new(path).exists()),
        )
        .and_then(|path| {
            path.map(|path| {
                ModelScene::new(
                    &self.ctx,
                    target.format(),
                    path,
                    self.max_texture_dim,
                    &self.settings.settings,
                )
                .map(Box::new)
            })
            .transpose()
        })
        .unwrap_or_else(|error| {
            diag!("failed to load model; continuing without a model: {error}");
            None
        });
        if let Some(scene) = scene.as_mut() {
            scene.set_view(
                self.settings.settings.view.zoom,
                (
                    self.settings.settings.view.pan_x,
                    self.settings.settings.view.pan_y,
                ),
            );
            scene.set_render_config(
                self.settings.settings.render.max_render_height,
                self.settings.settings.render.resize_debounce_ms,
                self.settings.settings.render.anisotropy,
                window.scale_factor() as f32,
            );
            scene.set_background(&self.ctx, &self.settings.settings.background.path.clone());
        }
        if self.debug_tracking {
            if let Some(scene) = scene.as_mut() {
                scene.enable_debug_tracking();
            } else {
                diag!("tracking: debug fake source requested but no model loaded");
            }
        }
        if self.tracking_metrics
            && let Some(scene) = scene.as_mut()
        {
            scene.enable_tracking_metrics();
        }
        if scene.is_some() {
            self.note_active_model(active_id, path.map(std::path::Path::new));
        }
        window.request_redraw();
        self.main_id = Some(window.id());
        self.main_window = Some(window.clone());
        self.model_format = Some(target.format());

        // Index cameras once at boot so the Camera tab is populated without a
        // Rescan click. The saved camera is preselected when results arrive.
        self.enumerated = true;
        self.enumerate_devices();

        // One egui context, shared by egui-winit (events) and egui-wgpu (render).
        let egui_ctx = egui::Context::default();
        crate::ui::theme::install(&egui_ctx);
        // egui-winit supplies native pixels-per-point; setting zoom here too would
        // square the scale on HiDPI and desync drawing from click hit-testing.
        let pixels_per_point = std::env::var("ARGON_UI_SCALE")
            .ok()
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|value| *value > 0.0)
            .unwrap_or(window.scale_factor() as f32);
        let mut egui_state = egui_winit::State::new(
            egui_ctx,
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(pixels_per_point),
            None,
            None,
        );
        egui_state.set_max_texture_side(self.ctx.device.limits().max_texture_dimension_2d as usize);
        self.egui_state = Some(egui_state);
        self.egui_renderer = Some(egui_wgpu::Renderer::new(
            &self.ctx.device,
            target.format(),
            egui_wgpu::RendererOptions::default(),
        ));

        self.windows.insert(
            window.id(),
            WindowState {
                window,
                content: Content::Model { target, scene },
            },
        );
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Modes { index, result } => {
                self.probing_modes = false;
                let modes = result.unwrap_or_default();
                self.mode_device = Some(index);
                if let Some(devices) = self.hub.devices.lock().ok().as_mut() {
                    devices.probing_modes = false;
                    devices.modes = modes.iter().map(|mode| mode.label.clone()).collect();
                    devices.selected_mode = (!modes.is_empty()).then_some(0);
                }
                self.camera_modes = modes;
            }
            UserEvent::SwapModel { id, path } => {
                self.model_loading = None;
                let format = self.model_format;
                let result = format
                    .ok_or_else(|| "the model surface is not ready".into())
                    .and_then(|format| {
                        ModelScene::new(
                            &self.ctx,
                            format,
                            &path,
                            self.max_texture_dim,
                            &self.settings.settings,
                        )
                    });
                match result {
                    Ok(mut scene) => {
                        scene.set_view(self.view_zoom, self.view_pan);
                        scene.set_render_config(
                            self.settings.settings.render.max_render_height,
                            self.settings.settings.render.resize_debounce_ms,
                            self.settings.settings.render.anisotropy,
                            self.main_window().scale_factor() as f32,
                        );
                        scene.set_background(
                            &self.ctx,
                            &self.settings.settings.background.path.clone(),
                        );
                        if self.debug_tracking {
                            scene.enable_debug_tracking();
                        }
                        if self.tracking_metrics {
                            scene.enable_tracking_metrics();
                        }
                        if let Some(main) = self.main_id
                            && let Some(state) = self.windows.get_mut(&main)
                            && let Content::Model { scene: slot, .. } = &mut state.content
                        {
                            *slot = Some(Box::new(scene));
                        }
                        self.model_load_error = None;
                        self.note_active_model(Some(id.clone()), Some(&path));
                        self.settings
                            .apply_asset_selection(Some(&id), None, false, false);
                    }
                    Err(error) => {
                        let message = error.to_string();
                        self.model_load_error = Some((id, message));
                        diag!("failed to load model; keeping the previous one: {error}");
                    }
                }
                if let Some(id) = self.main_id
                    && let Some(state) = self.windows.get(&id)
                {
                    state.window.request_redraw();
                }
            }
            UserEvent::LandmarkerLoaded { id, result } => {
                if self.landmarker_loading.as_deref() != Some(id.as_str()) {
                    return;
                }
                self.landmarker_loading = None;
                match result {
                    Ok(()) => {
                        self.landmarker_error = None;
                        self.settings.settings.model = id.clone();
                        self.settings.session.last_landmarker = Some(id);
                        self.settings.persist();
                    }
                    Err(error) => {
                        self.landmarker_error = Some(error);
                        self.main_window().request_redraw();
                    }
                }
            }
            UserEvent::OpenWindow {
                title,
                size,
                position,
                kind,
                reply,
            } => {
                let mut attributes = Window::default_attributes()
                    .with_title(&title)
                    .with_inner_size(LogicalSize::new(size.0, size.1))
                    .with_min_inner_size(LogicalSize::new(320.0, 180.0));
                if let Some((x, y)) = position {
                    attributes = attributes.with_position(PhysicalPosition::new(x, y));
                }
                match event_loop.create_window(attributes) {
                    Ok(window) => {
                        let id = window.id();
                        let window = Arc::new(window);
                        let content = match kind {
                            WindowKind::Camera => {
                                let preview_interval =
                                    frame_interval(self.settings.settings.performance.preview_fps);
                                match Self::build_camera_window(
                                    &self.ctx,
                                    &window,
                                    preview_interval,
                                    self.settings.settings.renderer.show_fps,
                                    self.settings.settings.renderer.low_fps_threshold,
                                    self.settings.settings.renderer.low_fps_warning,
                                ) {
                                    Ok((target, view)) => {
                                        window.request_redraw();
                                        Content::Camera {
                                            target,
                                            view: Box::new(view),
                                        }
                                    }
                                    Err(error) => {
                                        diag!("failed to initialize camera window: {error}");
                                        Content::Empty
                                    }
                                }
                            }
                        };
                        self.windows.insert(id, WindowState { window, content });
                        self.refresh_preview_subscription();
                        let _ = reply.send(id);
                    }
                    Err(error) => diag!("failed to open window: {error}"),
                }
            }
            UserEvent::CloseWindow(id) => {
                self.windows.remove(&id);
                self.refresh_preview_subscription();
            }
            UserEvent::CameraData => {
                // The service signals data on each frame and on state changes
                // that follow a frame read (e.g. device loss). Reflect the
                // latest status in the UI when the popup is open.
                if self.ui.settings_open
                    && let Some(id) = self.main_id
                    && let Some(state) = self.windows.get(&id)
                {
                    state.window.request_redraw();
                }
                let Some(preview) = self.camera.consume_notification() else {
                    return;
                };
                let status = self.camera.status();
                if preview.generation != status.generation {
                    return;
                }
                let ep = match status.state {
                    State::Running { provider, .. } => provider,
                    _ => return,
                };
                if let Some(state) = self
                    .windows
                    .values_mut()
                    .find(|state| matches!(state.content, Content::Camera { .. }))
                {
                    if state.window.is_visible() == Some(false)
                        || state.window.is_minimized() == Some(true)
                    {
                        return;
                    }
                    let Content::Camera { view, .. } = &mut state.content else {
                        unreachable!()
                    };
                    let accepted = view.push_frame(CameraFrame {
                        rgba: preview.frame.rgba,
                        width: preview.frame.width,
                        height: preview.frame.height,
                        landmarks: preview.landmarks,
                    });
                    if view.ep_name != ep {
                        state.window.set_title(&format!("Camera - {ep}"));
                        view.ep_name = ep;
                    }
                    if accepted {
                        state.window.request_redraw();
                    }
                }
            }
            UserEvent::Devices(result) => {
                self.enumerating = false;
                let mut devices = self.hub.devices.lock().unwrap();
                devices.scanning = false;
                let mut probe_index = None;
                match result {
                    Ok(list) => {
                        devices.items = list.iter().map(|(name, _)| name.clone()).collect();
                        devices.indexes = list.iter().map(|(_, index)| *index).collect();
                        // Preselect the last-used camera from settings.toml when
                        // it is still present in the indexed list.
                        let saved = self.settings.session.last_camera.clone();
                        self.ui.selected_device = preselect_saved(&saved, &devices);
                        probe_index = self
                            .ui
                            .selected_device
                            .and_then(|position| devices.indexes.get(position).copied());
                    }
                    Err(error) => diag!("camera: device listing failed: {error}"),
                }
                drop(devices);
                if let Some(index) = probe_index {
                    self.probe_modes(index);
                }
                if self.ui.settings_open
                    && let Some(id) = self.main_id
                    && let Some(state) = self.windows.get(&id)
                {
                    state.window.request_redraw();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self.main_id == Some(window_id) {
            // Feed the main window's pointer/keyboard events to egui before the
            // redraw collects them; RedrawRequested itself is not UI input.
            if !matches!(event, WindowEvent::RedrawRequested) {
                let window = self.main_window();
                if let Some(egui_state) = self.egui_state.as_mut() {
                    let repaint = egui_state.on_window_event(&window, &event).repaint;
                    if repaint {
                        window.request_redraw();
                    }
                }
            }
        }
        let main_redraw =
            self.main_id == Some(window_id) && matches!(event, WindowEvent::RedrawRequested);
        let due = if main_redraw {
            let due = self.due_for_frame();
            if due {
                self.run_ui_frame();
            }
            due
        } else {
            true
        };

        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => {
                if self.main_id == Some(window_id) {
                    self.camera_shutdown_attempted = true;
                    self.camera.shutdown();
                    event_loop.exit();
                } else {
                    self.windows.remove(&window_id);
                    self.refresh_preview_subscription();
                }
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    match &mut state.content {
                        Content::Camera { target, .. } => {
                            let fixed = preview_size(size);
                            if fixed != size {
                                let _ = state.window.request_inner_size(fixed);
                            }
                            let logical: LogicalSize<u32> =
                                fixed.to_logical(state.window.scale_factor());
                            self.settings.settings.camera.preview_width = logical.width.max(1);
                            self.settings.settings.camera.preview_height = logical.height.max(1);
                            self.settings.persist();
                            target.resize(&self.ctx, fixed);
                        }
                        Content::Model { target, .. } => target.resize(&self.ctx, size),
                        Content::Empty => {}
                    }
                }
                state.window.request_redraw();
            }
            WindowEvent::Moved(position) => {
                if matches!(state.content, Content::Camera { .. })
                    && (self.settings.settings.camera.preview_x != Some(position.x)
                        || self.settings.settings.camera.preview_y != Some(position.y))
                {
                    self.settings.settings.camera.preview_x = Some(position.x);
                    self.settings.settings.camera.preview_y = Some(position.y);
                    self.settings.persist();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Content::Model { target, .. } = &mut state.content {
                    let size = state.window.inner_size();
                    if size.width > 0 && size.height > 0 {
                        target.resize(&self.ctx, size);
                    }
                }
                state.window.request_redraw();
            }
            WindowEvent::RedrawRequested => match &mut state.content {
                Content::Model { target, scene } => {
                    if !due {
                        return;
                    }
                    let now = Instant::now();
                    let dt = self
                        .last_frame
                        .map(|previous| (now - previous).as_secs_f32())
                        .unwrap_or(1.0 / 60.0)
                        .min(MAX_FRAME_DT);
                    self.last_frame = Some(now);
                    let frame = match target.acquire(&self.ctx, &state.window) {
                        Ok(Some(frame)) => frame,
                        Ok(None) => return,
                        Err(error) => {
                            diag!("failed to render main window: {error}");
                            event_loop.exit();
                            return;
                        }
                    };
                    let view = frame
                        .texture
                        .create_view(&wgpu::TextureViewDescriptor::default());
                    let (width, height) = (frame.texture.width(), frame.texture.height());
                    let mut encoder =
                        self.ctx
                            .device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("argon.background-encoder"),
                            });
                    let tracking = self.camera.tracking().map(|tracking| TrackingSample {
                        frame: tracking.frame,
                        timestamp: tracking.timestamp,
                        sequence: tracking.sequence,
                        solve_us: tracking.solve_us,
                        solved: tracking.solved,
                        raw: tracking.raw,
                        filtered: tracking.filtered,
                        eye_ratio: tracking.eye_ratio,
                        gate_stats: tracking.gate_stats,
                    });
                    let result = match scene {
                        Some(scene) => {
                            scene.set_tracking(tracking);
                            scene.set_render_config(
                                self.settings.settings.render.max_render_height,
                                self.settings.settings.render.resize_debounce_ms,
                                self.settings.settings.render.anisotropy,
                                state.window.scale_factor() as f32,
                            );
                            scene.encode(&self.ctx, &view, width, height, dt)
                        }
                        None => {
                            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("argon.background-pass"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: &view,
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
                            }));
                            Ok(encoder)
                        }
                    };
                    let Ok(model_encoder) = result else {
                        diag!("failed to render main window");
                        event_loop.exit();
                        return;
                    };
                    self.ctx.queue.submit([model_encoder.finish()]);

                    // UI on top of the model, in its own encoder so its
                    // load-op reads what the model pass just wrote.
                    if let (Some(egui_renderer), Some((primitives, textures_delta))) =
                        (self.egui_renderer.as_mut(), self.pending_primitives.take())
                    {
                        let scale = state.window.scale_factor() as f32;
                        let screen = egui_wgpu::ScreenDescriptor {
                            size_in_pixels: [width, height],
                            pixels_per_point: scale,
                        };
                        for (id, image_delta) in &textures_delta.set {
                            egui_renderer.update_texture(
                                &self.ctx.device,
                                &self.ctx.queue,
                                *id,
                                image_delta,
                            );
                        }
                        let mut ui_encoder = self.ctx.device.create_command_encoder(
                            &wgpu::CommandEncoderDescriptor {
                                label: Some("argon.ui-encoder"),
                            },
                        );
                        let mut buffers = egui_renderer.update_buffers(
                            &self.ctx.device,
                            &self.ctx.queue,
                            &mut ui_encoder,
                            &primitives,
                            &screen,
                        );
                        {
                            let surface_view = frame.texture.create_view(&Default::default());
                            let mut pass = ui_encoder
                                .begin_render_pass(&wgpu::RenderPassDescriptor {
                                    label: Some("argon.ui-pass"),
                                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                        view: &surface_view,
                                        resolve_target: None,
                                        ops: wgpu::Operations {
                                            load: wgpu::LoadOp::Load,
                                            store: wgpu::StoreOp::Store,
                                        },
                                        depth_slice: None,
                                    })],
                                    ..Default::default()
                                })
                                .forget_lifetime();
                            egui_renderer.render(&mut pass, &primitives, &screen);
                        }
                        buffers.push(ui_encoder.finish());
                        self.ctx.queue.submit(buffers);
                        for id in &textures_delta.free {
                            egui_renderer.free_texture(id);
                        }
                    }

                    state.window.pre_present_notify();
                    frame.present();
                    self.frame_trace
                        .line(format_args!("{} present", crate::logging::now_ms()));
                }
                Content::Camera { target, view } => {
                    // Camera render failures must not close the main model window.
                    if let Err(error) = render_camera_window(&self.ctx, &state.window, target, view)
                    {
                        diag!("failed to render camera window: {error}");
                    }
                }
                Content::Empty => {}
            },
            WindowEvent::CursorMoved { position, .. } => {
                if self.main_id == Some(window_id) {
                    self.cursor_pos = (position.x as f64, position.y as f64);
                    if self.panning
                        && let Some((lx, ly)) = self.last_cursor
                    {
                        let window = self.main_window();
                        let size = window.inner_size();
                        let dx = (position.x as f64 - lx) as f32;
                        let dy = (position.y as f64 - ly) as f32;
                        let clip_dx = 2.0 * dx / size.width.max(1) as f32;
                        let clip_dy = -2.0 * dy / size.height.max(1) as f32;
                        self.view_pan = crate::view::apply_pan(
                            self.view_pan,
                            (clip_dx, clip_dy),
                            self.view_zoom,
                        );
                        if let Some(state) = self.windows.get_mut(&window_id)
                            && let Content::Model {
                                scene: Some(scene), ..
                            } = &mut state.content
                        {
                            scene.set_view(self.view_zoom, self.view_pan);
                        }
                        self.last_cursor = Some((position.x as f64, position.y as f64));
                    }
                }
            }
            WindowEvent::MouseInput {
                state: btn_state,
                button: winit::event::MouseButton::Right,
                ..
            } => {
                if self.main_id == Some(window_id) {
                    match btn_state {
                        winit::event::ElementState::Pressed => {
                            let over_ui = self
                                .egui_state
                                .as_ref()
                                .is_some_and(|s| s.egui_ctx().egui_wants_pointer_input());
                            if !model_pointer_input_allowed(over_ui) {
                                return;
                            }
                            self.panning = true;
                            self.last_cursor = Some(self.cursor_pos);
                        }
                        winit::event::ElementState::Released => {
                            self.panning = false;
                            self.last_cursor = None;
                            self.settings.settings.view.zoom = self.view_zoom;
                            self.settings.settings.view.pan_x = self.view_pan.0;
                            self.settings.settings.view.pan_y = self.view_pan.1;
                            self.settings.persist();
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.main_id == Some(window_id) {
                    let over_ui = self
                        .egui_state
                        .as_ref()
                        .is_some_and(|s| s.egui_ctx().egui_wants_pointer_input());
                    if !model_pointer_input_allowed(over_ui) {
                        return;
                    }
                    let (dx, dy) = match delta {
                        winit::event::MouseScrollDelta::LineDelta(x, y) => (x, y),
                        winit::event::MouseScrollDelta::PixelDelta(pos) => {
                            (pos.x as f32, pos.y as f32)
                        }
                    };
                    let scroll = if dy != 0.0 { dy } else { dx };
                    if scroll != 0.0 {
                        let window = self.main_window();
                        let size = window.inner_size();
                        let cursor = self.cursor_pos;
                        let clip_cursor = (
                            2.0 * cursor.0 as f32 / size.width.max(1) as f32 - 1.0,
                            1.0 - 2.0 * cursor.1 as f32 / size.height.max(1) as f32,
                        );
                        let (new_zoom, new_pan) = crate::view::apply_zoom(
                            self.view_zoom,
                            scroll,
                            clip_cursor,
                            self.view_pan,
                        );
                        self.view_zoom = new_zoom;
                        self.view_pan = new_pan;
                        if let Some(state) = self.windows.get_mut(&window_id)
                            && let Content::Model {
                                scene: Some(scene), ..
                            } = &mut state.content
                        {
                            scene.set_view(self.view_zoom, self.view_pan);
                        }
                        self.settings.settings.view.zoom = self.view_zoom;
                        self.settings.settings.view.pan_x = self.view_pan.0;
                        self.settings.settings.view.pan_y = self.view_pan.1;
                        self.settings.persist();
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        for binding in self.settings.keybinds.poll_global() {
            self.apply_binding(&binding);
        }
        let animating = self.main_id.is_some_and(|id| {
            self.windows.get(&id).is_some_and(|state| {
                matches!(state.content, Content::Model { scene: Some(_), .. })
                    && state.window.is_visible() == Some(true)
                    && state.window.is_minimized() != Some(true)
            })
        });

        if animating {
            let now = Instant::now();
            let interval = self.frame_interval_for();
            let deadline = *self.next_frame.get_or_insert(now);
            if now >= deadline && !self.frame_requested {
                self.frame_requested = true;
                if let Some(window) = self.main_window.as_ref() {
                    window.request_redraw();
                }
            }
            let wake = if now >= deadline {
                now + interval
            } else {
                deadline
            };
            event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + GLOBAL_KEY_POLL));
            self.last_frame = None;
            self.next_frame = None;
            self.frame_requested = false;
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if !self.camera_shutdown_attempted {
            self.camera_shutdown_attempted = true;
            self.camera.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{model_pointer_input_allowed, preview_size};

    #[test]
    fn camera_preview_resizes_to_sixteen_by_nine() {
        assert_eq!(
            preview_size(winit::dpi::PhysicalSize::new(800, 600)),
            winit::dpi::PhysicalSize::new(800, 450)
        );
        assert_eq!(
            preview_size(winit::dpi::PhysicalSize::new(640, 360)),
            winit::dpi::PhysicalSize::new(640, 360)
        );
        assert_eq!(
            preview_size(winit::dpi::PhysicalSize::new(100, 50)),
            winit::dpi::PhysicalSize::new(320, 180)
        );
    }

    #[test]
    fn model_input_ignored_when_pointer_over_ui() {
        assert!(!model_pointer_input_allowed(true));
    }

    #[test]
    fn model_input_allowed_over_model_area() {
        assert!(model_pointer_input_allowed(false));
    }
}
