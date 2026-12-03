use std::error::Error;
use std::path::Path;

use crate::config::Config;
use crate::model;
use crate::renderer::GpuContext;
use crate::settings::Settings;
use crate::window::{UserEvent, WindowManager};
use crate::{assets, gpu, ort, settings, window};

pub(crate) fn run(settings: Settings, raw_args: Vec<String>) -> Result<(), Box<dyn Error>> {
    if let Some(index) = raw_args.iter().position(|arg| arg == "--tracking-record") {
        let path = raw_args
            .get(index + 1)
            .ok_or_else(|| std::io::Error::other("--tracking-record needs a file path"))?;
        return crate::tracking_tool::record(Path::new(path));
    }
    if let Some(index) = raw_args.iter().position(|arg| arg == "--tracking-replay") {
        let path = raw_args
            .get(index + 1)
            .ok_or_else(|| std::io::Error::other("--tracking-replay needs a recording path"))?;
        let character = raw_args
            .get(index + 2)
            .filter(|arg| !arg.starts_with("--"))
            .map(Path::new);
        let with_effects = raw_args.iter().any(|arg| arg == "--with-effects");
        return crate::tracking_tool::replay(Path::new(path), character, with_effects);
    }

    let debug = settings.debug;
    let mut settings_store = settings::SettingsStore::from_settings(settings);
    if raw_args.iter().any(|arg| arg == "--version") {
        crate::logging::cli(format!("Argon {}", env!("CARGO_PKG_VERSION")));
        return Ok(());
    }
    if raw_args.iter().any(|arg| arg == "--factory-reset") {
        let path = settings::settings_path().ok_or_else(|| {
            std::io::Error::other("cannot locate the executable directory for a factory reset")
        })?;
        settings::factory_reset(&path)?;
        crate::cli!("settings reset to defaults: {}", path.display());
        return Ok(());
    }
    if let Some(index) = raw_args.iter().position(|arg| arg == "--inspect-model") {
        let path = raw_args.get(index + 1).ok_or_else(|| {
            std::io::Error::other("--inspect-model needs a model folder or .model3.json path")
        })?;
        return model::inspect_model(Path::new(path));
    }

    let gpus = gpu::detect();
    if raw_args.iter().any(|arg| arg == "--list-gpus") {
        gpu::print_table(&gpus);
        return Ok(());
    }

    let (mut config, mut warnings) = Config::parse(&settings_store.settings);
    let asset_root = assets::root(config.assets_root.as_deref())?;
    let (characters, landmarkers) = match &asset_root {
        Some(root) => (
            assets::scan::scan_characters(&root.join("character")),
            ort::discovery::scan(&root.join("model")),
        ),
        None => (Vec::new(), Vec::new()),
    };
    assets::select::log_entries("character", &characters);
    assets::select::log_entries("landmarker", &landmarkers);

    let (render_index, render_warnings) = config.resolve_render_gpu(&gpus);
    warnings.extend(render_warnings);
    let saved_model_missing = config.model.as_deref().filter(|wanted| {
        !landmarkers.iter().any(|entry| {
            matches!(
                entry,
                assets::scan::Entry::Valid { id, .. } if id == wanted
            )
        })
    });
    let selection = assets::select::resolve(
        &characters,
        &landmarkers,
        config.character_id.as_deref(),
        config.model.as_deref(),
        config.landmarker_id.as_deref(),
        config.model_path.as_deref(),
        settings_store.session.last_character.as_deref(),
        settings_store.session.last_landmarker.as_deref(),
        &mut warnings,
    );
    settings_store.apply_asset_selection(
        selection.character_id.as_deref(),
        if selection.landmarker_is_default {
            None
        } else {
            selection.landmarker_id.as_deref()
        },
        selection.stale_character,
        selection.stale_landmarker,
    );
    if saved_model_missing.is_some() && !settings_store.settings.model.is_empty() {
        settings_store.settings.model.clear();
        settings_store.persist();
    }
    match (&selection.character_id, &selection.character_path) {
        (Some(id), Some(path)) => {
            crate::diag!("asset: character selected id={id} path={}", path.display())
        }
        _ if config.model_path.is_some() => crate::diag!(
            "asset: character selected path={}",
            config.model_path.as_deref().unwrap_or_default()
        ),
        _ => crate::diag!("asset: character selected none"),
    }
    match &selection.landmarker_id {
        Some(id) => {
            let path = landmarkers.iter().find_map(|entry| match entry {
                assets::scan::Entry::Valid {
                    id: found, path, ..
                } if found == id => Some(path),
                _ => None,
            });
            match path {
                Some(path) => {
                    crate::diag!("asset: landmarker selected id={id} path={}", path.display())
                }
                None => crate::diag!("asset: landmarker selected id={id} path=unknown"),
            }
        }
        None => crate::diag!("asset: landmarker selected none"),
    }

    let model = selection.landmarker_id.as_deref().and_then(|id| {
        let path = landmarkers.iter().find_map(|entry| match entry {
            assets::scan::Entry::Valid {
                id: found, path, ..
            } if found == id => Some(path),
            _ => None,
        })?;
        match ort::discovery::verify_selected(path) {
            Ok(files) => Some(ort::discovery::LandmarkerChoice {
                id: id.to_string(),
                files,
            }),
            Err(error) => {
                crate::diag!("asset: landmarker id={id} cannot be loaded: {error}");
                None
            }
        }
    });
    if model.is_none() {
        warnings.push("no valid landmarker is available; camera inference cannot start".into());
    }
    if config.model_path.is_none() {
        config.model_path = selection
            .character_path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned());
    }

    if raw_args.iter().any(|arg| arg == "--headless") {
        return crate::headless::render(
            &settings_store.settings,
            &raw_args,
            &gpus,
            render_index,
            config.model_path.as_deref(),
        );
    }

    let runtime = ort::runtime::RuntimeChoice::new(
        settings_store.settings.gpu.landmarker.clone(),
        gpus.clone(),
        None,
    );
    let (_, plan_warnings) = runtime.resolve();
    warnings.extend(plan_warnings);
    for warning in &warnings {
        crate::diag!("config: {warning}");
    }

    if raw_args.iter().any(|arg| arg == "--test-ep") {
        let label = ort::test_ep(model)?;
        crate::logging::cli(format!("provider verified: {label}"));
        return Ok(());
    }
    if let Some(index) = raw_args.iter().position(|arg| arg == "--tracking-jitter") {
        let seconds = raw_args
            .get(index + 1)
            .and_then(|value| value.parse::<f32>().ok())
            .ok_or_else(|| std::io::Error::other("--tracking-jitter needs a number of seconds"))?;
        let choice = model.ok_or_else(|| {
            std::io::Error::other("no valid landmarker is available for --tracking-jitter")
        })?;
        return ort::jitter::sample_live(
            choice,
            runtime.clone(),
            settings_store.settings.clone(),
            seconds,
        );
    }

    let ctx = pollster::block_on(GpuContext::new(render_index, &gpus))
        .map_err(|error| format!("failed to initialize GPU: {error}"))?;

    if config.profile {
        let device = ctx.device.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(5));
                if let Some(report) = device.generate_allocator_report() {
                    crate::diag!(
                        "profile-vram: allocated {} reserved {} (wgpu allocator)",
                        report.total_allocated_bytes,
                        report.total_reserved_bytes
                    );
                }
            }
        });
    }

    let event_loop = winit::event_loop::EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let hub = window::UiHub::default();
    let model_slot: ort::ModelSlot = std::sync::Arc::new(std::sync::Mutex::new(model));
    let camera = ort::camera_service(
        model_slot.clone(),
        runtime.clone(),
        config.no_infer,
        config.profile,
        settings_store.settings.clone(),
        {
            let proxy = proxy.clone();
            move |signal| {
                if matches!(signal, ort::service::Signal::Data) {
                    let _ = proxy.send_event(UserEvent::CameraData);
                }
            }
        },
    );
    let saved_camera = settings_store.session.last_camera.clone();
    let camera_on = settings_store.settings.camera.on;
    let tracking_metrics = settings_store.settings.debug_settings.tracking_metrics;
    let window_width = settings_store.settings.view.window_width;
    let window_height = settings_store.settings.view.window_height;
    let mut wm = WindowManager::new(
        ctx,
        camera.clone(),
        config.max_texture_dim,
        hub,
        proxy,
        settings_store,
        runtime,
        model_slot,
    )?;
    wm.set_main_window(
        "Argon",
        window_width,
        window_height,
        config.model_path.as_deref(),
    );
    if let Some(id) = saved_model_missing {
        wm.note_saved_model_missing(id);
    }
    if config.model_path.is_none() {
        wm.open_models_tab();
    }
    if debug && raw_args.iter().any(|arg| arg == "--debug-tracking") {
        wm.enable_debug_tracking();
    }
    if debug && (raw_args.iter().any(|arg| arg == "--debug-metrics") || tracking_metrics) {
        wm.enable_tracking_metrics();
    }
    start_camera_at_launch(&camera, &config, &mut wm, saved_camera, camera_on)?;

    let result = event_loop.run_app(&mut wm);
    if !wm.camera_shutdown_attempted() {
        camera.shutdown();
    }
    result?;
    Ok(())
}

fn start_camera_at_launch(
    camera: &ort::service::CameraService,
    config: &Config,
    wm: &mut WindowManager,
    saved_camera: settings::LastCamera,
    camera_on: bool,
) -> Result<(), Box<dyn Error>> {
    if config.camera_enabled() {
        camera.start(ort::source::StartRequest {
            index: config.camera.index,
            width: config.camera.width,
            height: config.camera.height,
            fps: config.camera.fps,
            format: config.camera.format.clone(),
        })?;
        return Ok(());
    }
    let decision = if config.no_camera || !camera_on {
        settings::StartupDecision::Off
    } else {
        let devices = camera
            .list_devices()
            .recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|error| error.to_string())
            .and_then(|inner| inner)
            .unwrap_or_default();
        settings::startup_decision(
            false,
            config.no_camera,
            0,
            &saved_camera,
            camera_on,
            &devices,
        )
    };
    match decision {
        settings::StartupDecision::Restore(index) => {
            camera.start(ort::source::StartRequest {
                index,
                width: config.camera.width,
                height: config.camera.height,
                fps: config.camera.fps,
                format: config.camera.format.clone(),
            })?;
            Ok(())
        }
        settings::StartupDecision::Missing => {
            wm.note_saved_camera_missing();
            Ok(())
        }
        _ => Ok(()),
    }
}
