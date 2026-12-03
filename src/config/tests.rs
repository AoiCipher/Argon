use super::*;
use crate::gpu::{self, GpuInfo};
use std::collections::HashMap;

fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |key| map.get(key).cloned()
}

fn parse(pairs: &[(&str, &str)]) -> (Config, Vec<String>) {
    Config::from_vars(vars(pairs))
}

#[test]
fn settings_are_the_only_configuration_source() {
    let settings = crate::settings::Settings {
        character: crate::settings::CharacterSettings {
            model_path: "avatar.model3.json".into(),
            assets_root: "some/assets".into(),
        },
        gpu: crate::settings::GpuSettings {
            landmarker: "cpu".into(),
            ..crate::settings::GpuSettings::default()
        },
        render: crate::settings::RenderSettings {
            max_texture_size: 999,
            ..crate::settings::RenderSettings::default()
        },
        camera: crate::settings::CameraSettings {
            no_camera: true,
            ..crate::settings::CameraSettings::default()
        },
        debug_settings: crate::settings::DebugSettings {
            profile: true,
            ..crate::settings::DebugSettings::default()
        },
        ..crate::settings::Settings::default()
    };
    let (config, warnings) = Config::parse(&settings);
    assert_eq!(config.model_path.as_deref(), Some("avatar.model3.json"));
    assert_eq!(config.character_id, None);
    assert_eq!(config.landmarker_id, None);
    assert_eq!(config.assets_root.as_deref(), Some("some/assets"));
    assert!(config.no_camera && config.profile);
    assert_eq!(config.landmarker, LandmarkerTarget::Cpu);
    assert_eq!(config.max_texture_size, 999);
    assert!(warnings.is_empty(), "{warnings:?}");
}

fn landmarker(pairs: &[(&str, &str)]) -> LandmarkerTarget {
    parse(pairs).0.landmarker
}

#[test]
fn defaults_when_nothing_is_set() {
    let (config, warnings) = parse(&[]);
    assert_eq!(config.model_path, None);
    assert_eq!(config.character_id, None);
    assert_eq!(config.landmarker_id, None);
    assert_eq!(config.assets_root, None);
    assert_eq!(config.render_gpu, None);
    assert_eq!(config.landmarker, LandmarkerTarget::Auto);
    assert_eq!(
        config.camera,
        CameraSetup {
            index: 0,
            width: 640,
            height: 480,
            fps: 30,
            format: "YUYV".into(),
        }
    );
    assert!(!config.no_camera && !config.no_infer && !config.profile);
    assert_eq!(
        config.max_texture_size,
        crate::settings::Settings::default().render.max_texture_size
    );
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn paths_and_ids_keep_their_exact_spaces() {
    let (config, warnings) = parse(&[
        (
            "character.model_path",
            "  models/avatar model  .model3.json  ",
        ),
        ("character.id", " cheetah  vtuber "),
        ("character.landmarker_id", " mediapipe "),
        ("character.assets_root", " C:\\my assets\\ "),
    ]);
    assert_eq!(
        config.model_path.as_deref(),
        Some("  models/avatar model  .model3.json  ")
    );
    assert_eq!(config.character_id.as_deref(), Some(" cheetah  vtuber "));
    assert_eq!(config.landmarker_id.as_deref(), Some(" mediapipe "));
    assert_eq!(config.assets_root.as_deref(), Some(" C:\\my assets\\ "));
    assert!(warnings.is_empty(), "{warnings:?}");

    let (config, warnings) = parse(&[("character.model_path", ""), ("character.assets_root", "")]);
    assert_eq!(config.model_path, None);
    assert_eq!(config.assets_root, None);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn every_provider_spelling_is_accepted() {
    assert_eq!(
        landmarker(&[("gpu.landmarker", "auto")]),
        LandmarkerTarget::Auto
    );
    assert_eq!(
        landmarker(&[("gpu.landmarker", "  ")]),
        LandmarkerTarget::Auto
    );
    assert_eq!(
        landmarker(&[("gpu.landmarker", "CPU")]),
        LandmarkerTarget::Cpu
    );
    assert_eq!(
        landmarker(&[("gpu.landmarker", "cuda")]),
        LandmarkerTarget::Cuda(None)
    );
    assert_eq!(
        landmarker(&[("gpu.landmarker", "CUDA:0")]),
        LandmarkerTarget::Cuda(Some(0))
    );
    assert_eq!(
        landmarker(&[("gpu.landmarker", "directml:1")]),
        LandmarkerTarget::DirectMl(Some(1))
    );
    assert_eq!(
        landmarker(&[("gpu.landmarker", "dml")]),
        LandmarkerTarget::DirectMl(None)
    );
    assert_eq!(
        landmarker(&[("gpu.landmarker", "DML:2")]),
        LandmarkerTarget::DirectMl(Some(2))
    );
    assert_eq!(
        landmarker(&[("gpu.landmarker", "RTX 3060")]),
        LandmarkerTarget::Name("rtx 3060".to_string())
    );
}

#[test]
fn a_bad_index_suffix_is_rejected_to_auto_with_a_warning() {
    for bad in ["cuda:x", "cuda:", "dml:-1", "directml:1.5"] {
        let (config, warnings) = parse(&[("gpu.landmarker", bad)]);
        let reason = format!("{bad} should not parse as an index");
        assert_eq!(config.landmarker, LandmarkerTarget::Auto, "{reason}");
        assert_eq!(warnings.len(), 1, "{reason}: {warnings:?}");
        assert!(warnings[0].contains(bad), "{warnings:?}");
    }
}

#[test]
fn unknown_provider_is_a_name_request_not_a_crash() {
    let (config, warnings) = parse(&[("gpu.landmarker", "vulkan")]);
    assert_eq!(
        config.landmarker,
        LandmarkerTarget::Name("vulkan".to_string())
    );
    assert!(warnings.is_empty());
    let (plan, resolve_warnings) = config.resolve_landmarker(&sample_gpus());
    assert_eq!(plan, LandmarkerPlan::Auto);
    assert_eq!(resolve_warnings.len(), 1, "{resolve_warnings:?}");
}

#[test]
fn render_gpu_must_be_an_integer() {
    for bad in ["abc", "-2", "1.5", ""] {
        let (config, warnings) = parse(&[("gpu.render", bad)]);
        let reason = format!("gpu.render=\"{bad}\" should not parse");
        if bad.is_empty() {
            assert_eq!(config.render_gpu, None, "{reason}");
            assert!(warnings.is_empty(), "{reason}: {warnings:?}");
        } else {
            assert_eq!(config.render_gpu, None, "{reason}");
            assert_eq!(warnings.len(), 1, "{reason}: {warnings:?}");
            assert!(warnings[0].contains("gpu.render"), "{warnings:?}");
        }
    }
    let (config, warnings) = parse(&[("gpu.render", " 1 ")]);
    assert_eq!(config.render_gpu, Some(1));
    assert!(warnings.is_empty());
}

#[test]
fn camera_values_fall_back_with_a_warning() {
    let (config, warnings) = parse(&[("camera.index", "nope"), ("camera.width", "-1")]);
    assert_eq!(config.camera.index, 0);
    assert_eq!(
        config.camera.width,
        crate::settings::Settings::default().camera.width
    );
    assert_eq!(
        config.camera.height,
        crate::settings::Settings::default().camera.height
    );
    assert_eq!(warnings.len(), 2, "{warnings:?}");
}

#[test]
fn camera_requests_gate_and_fall_back_with_warnings() {
    for on in ["false", "true"] {
        for no_camera in [false, true] {
            let mut pairs = vec![("camera.on", on)];
            if no_camera {
                pairs.push(("camera.no_camera", "true"));
            }
            let (config, warnings) = parse(&pairs);
            let case = format!("camera.on={on}, camera.no_camera={no_camera}: ");
            assert_eq!(config.camera_requested, on == "true", "{case}");
            assert_eq!(
                config.camera_enabled(),
                on == "true" && !no_camera,
                "{case}"
            );
            assert!(warnings.is_empty(), "{case}{warnings:?}");
        }
    }
    let (config, warnings) = parse(&[("camera.index", "2")]);
    assert_eq!(config.camera.index, 2);
    assert!(warnings.is_empty());
}

#[test]
fn flag_vars_are_presence_only() {
    let (config, _) = parse(&[
        ("camera.no_camera", "true"),
        ("camera.no_infer", "true"),
        ("debug.profile", "true"),
    ]);
    assert!(config.no_camera && config.no_infer && config.profile);
}

#[test]
fn texture_cap_rejects_zero_and_accepts_positive_values() {
    let (config, warnings) = parse(&[("render.max_texture_size", "0")]);
    assert_eq!(
        config.max_texture_size,
        crate::settings::Settings::default().render.max_texture_size
    );
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("render.max_texture_size"));
    assert!(warnings[0].contains("at least 1"));

    for cap in [1, 1024] {
        let raw = cap.to_string();
        let (config, warnings) = parse(&[("render.max_texture_size", &raw)]);
        assert_eq!(config.max_texture_size, cap);
        assert!(warnings.is_empty(), "{warnings:?}");
    }
}

fn sample_gpus() -> Vec<GpuInfo> {
    let mut amd = GpuInfo {
        index: 0,
        name: "AMD Radeon RX 7600".to_string(),
        vendor_id: gpu::VENDOR_AMD,
        device_id: 0x7,
        vram_bytes: 8 << 30,
        integrated: false,
        software: false,
        nvidia_ordinal: None,
    };
    let nv = GpuInfo {
        index: 1,
        name: "NVIDIA GeForce RTX 3060".to_string(),
        vendor_id: gpu::VENDOR_NVIDIA,
        device_id: 0x8,
        vram_bytes: 12 << 30,
        integrated: false,
        software: false,
        nvidia_ordinal: Some(0),
    };
    amd.device_id += 1;
    vec![amd, nv]
}

#[test]
fn requests_the_machine_cannot_honour_fall_back_to_auto() {
    let amd_only = vec![GpuInfo {
        index: 0,
        name: "AMD Radeon RX 7600".to_string(),
        vendor_id: gpu::VENDOR_AMD,
        device_id: 0x7,
        vram_bytes: 8 << 30,
        integrated: false,
        software: false,
        nvidia_ordinal: None,
    }];

    let (config, _) = parse(&[("gpu.landmarker", "cuda")]);
    let (plan, warnings) = config.resolve_landmarker(&amd_only);
    assert_eq!(plan, LandmarkerPlan::Auto);
    assert!(warnings[0].contains("no NVIDIA GPU"), "{warnings:?}");

    let (config, _) = parse(&[("gpu.landmarker", "cuda:0")]);
    let (plan, warnings) = config.resolve_landmarker(&sample_gpus());
    assert_eq!(
        plan,
        LandmarkerPlan::Gpu {
            ep: gpu::EpKind::Cuda,
            gpu: 1
        }
    );
    assert!(warnings.is_empty(), "{warnings:?}");

    let (config, _) = parse(&[("gpu.landmarker", "cuda:3")]);
    let (plan, warnings) = config.resolve_landmarker(&sample_gpus());
    assert_eq!(plan, LandmarkerPlan::Auto);
    assert!(warnings[0].contains("does not exist"), "{warnings:?}");

    let (config, _) = parse(&[("gpu.landmarker", "dml:9")]);
    let (plan, warnings) = config.resolve_landmarker(&sample_gpus());
    assert_eq!(plan, LandmarkerPlan::Auto);
    assert!(warnings[0].contains("not a GPU"), "{warnings:?}");

    let (config, _) = parse(&[("gpu.landmarker", "radeon")]);
    let (_plan, _) = config.resolve_landmarker(&sample_gpus());
    #[cfg(target_os = "windows")]
    assert_eq!(
        _plan,
        LandmarkerPlan::Gpu {
            ep: gpu::EpKind::DirectMl,
            gpu: 0
        }
    );

    let (config, _) = parse(&[("gpu.landmarker", "cpu")]);
    assert_eq!(config.resolve_landmarker(&[]).0, LandmarkerPlan::Cpu);
}

#[test]
fn a_named_gpu_gets_the_best_provider_for_it() {
    let (config, _) = parse(&[("gpu.landmarker", "rtx 3060")]);
    let (_plan, warnings) = config.resolve_landmarker(&sample_gpus());
    assert!(warnings.is_empty(), "{warnings:?}");
    #[cfg(target_os = "windows")]
    assert_eq!(
        _plan,
        LandmarkerPlan::Gpu {
            ep: gpu::EpKind::Cuda,
            gpu: 1
        }
    );

    let (config, _) = parse(&[("gpu.landmarker", "rx 7600")]);
    let (_plan, _) = config.resolve_landmarker(&sample_gpus());
    #[cfg(target_os = "windows")]
    assert_eq!(
        _plan,
        LandmarkerPlan::Gpu {
            ep: gpu::EpKind::DirectMl,
            gpu: 0
        }
    );
}

#[test]
fn settings_are_independent() {
    // Index 99 parses successfully but fails hardware validation.
    let (config, warnings) = parse(&[("gpu.render", "99"), ("gpu.landmarker", "cuda:0")]);
    assert!(warnings.is_empty(), "{warnings:?}");
    let gpus = sample_gpus();
    let (render, render_warnings) = config.resolve_render_gpu(&gpus);
    assert_eq!(render, None);
    assert!(
        render_warnings[0].contains("gpu.render=99"),
        "{render_warnings:?}"
    );
    assert_eq!(
        config.resolve_landmarker(&gpus).0,
        LandmarkerPlan::Gpu {
            ep: gpu::EpKind::Cuda,
            gpu: 1
        }
    );
}

#[test]
fn render_index_accepts_only_real_hardware() {
    let (config, _) = parse(&[("gpu.render", "0")]);
    assert_eq!(config.resolve_render_gpu(&sample_gpus()).0, Some(0));

    let software = vec![GpuInfo {
        index: 0,
        name: "Microsoft Basic Render Driver".to_string(),
        vendor_id: gpu::VENDOR_INTEL,
        device_id: 0,
        vram_bytes: 0,
        integrated: false,
        software: true,
        nvidia_ordinal: None,
    }];
    let (render, warnings) = config.resolve_render_gpu(&software);
    assert_eq!(render, None);
    assert!(warnings[0].contains("software adapter"), "{warnings:?}");
}

#[test]
fn legacy_argon_gpu_is_ignored_completely() {
    let (config, warnings) = parse(&[("debug.profile", "true")]);
    assert_eq!(config.render_gpu, None);
    assert!(warnings.is_empty(), "{warnings:?}");
}
