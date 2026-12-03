use super::*;

fn gpus() -> Vec<GpuInfo> {
    vec![
        GpuInfo {
            index: 0,
            name: "AMD Radeon RX 7600".into(),
            vendor_id: gpu::VENDOR_AMD,
            device_id: 0x7,
            vram_bytes: 8 << 30,
            integrated: false,
            software: false,
            nvidia_ordinal: None,
        },
        GpuInfo {
            index: 1,
            name: "NVIDIA GeForce RTX 3060".into(),
            vendor_id: gpu::VENDOR_NVIDIA,
            device_id: 0x8,
            vram_bytes: 12 << 30,
            integrated: false,
            software: false,
            nvidia_ordinal: Some(0),
        },
    ]
}

#[test]
fn options_come_from_the_inventory_not_hardcoded_values() {
    let choice = RuntimeChoice::new("auto".into(), gpus(), None);
    let options = choice.options();
    assert_eq!(options[0].value, "auto");
    assert_eq!(options[1].value, "cpu");
    assert!(options.iter().any(|o| o.value == "cuda:0"));
    #[cfg(target_os = "windows")]
    {
        assert!(options.iter().any(|o| o.value == "directml:0"));
        assert!(options.iter().any(|o| o.value == "directml:1"));
    }
    // An empty inventory still offers Auto and CPU, nothing invented.
    let empty = RuntimeChoice::new("auto".into(), Vec::new(), None);
    assert_eq!(empty.options().len(), 2);
}

#[test]
fn choice_round_trips_through_select_and_resolve() {
    let choice = RuntimeChoice::new("auto".into(), gpus(), None);
    choice.select("cpu").unwrap();
    assert_eq!(choice.current_value(), "cpu");
    assert_eq!(choice.resolve().0, LandmarkerPlan::Cpu);
    assert_eq!(choice.selected_position(), Some(1));
    // DirectML only exists on Windows; CUDA is offered wherever the inventory
    // has an NVIDIA card, so it exercises the same GPU round trip elsewhere.
    #[cfg(target_os = "windows")]
    let gpu_choice = ("directml:1", EpKind::DirectMl);
    #[cfg(not(target_os = "windows"))]
    let gpu_choice = ("cuda:0", EpKind::Cuda);
    choice.select(gpu_choice.0).unwrap();
    assert_eq!(
        choice.resolve().0,
        LandmarkerPlan::Gpu {
            ep: gpu_choice.1,
            gpu: 1
        }
    );
}

#[test]
fn invalid_or_unavailable_stored_value_falls_back_to_auto() {
    for stored in ["cuda:x", "bogus", "cuda:0", "directml:9"] {
        // No NVIDIA here for cuda:0; index 9 does not exist.
        let amd_only = vec![gpus()[0].clone()];
        let choice = RuntimeChoice::new(stored.into(), amd_only, None);
        assert_eq!(choice.resolve().0, LandmarkerPlan::Auto, "{stored}");
    }
    let missing = RuntimeChoice::new(String::new(), gpus(), None);
    assert_eq!(missing.resolve().0, LandmarkerPlan::Auto);
}

#[test]
fn change_is_allowed_while_running_but_not_for_unknown_runtimes() {
    let choice = RuntimeChoice::new("auto".into(), gpus(), None);
    assert!(choice.select("cpu").is_ok());
    assert_eq!(choice.current_value(), "cpu");
    assert!(choice.select("not-a-runtime").is_err());
    assert_eq!(choice.current_value(), "cpu");
}

#[test]
fn configured_override_wins_and_locks_the_choice() {
    let choice = RuntimeChoice::new("directml:1".into(), gpus(), Some("cpu".into()));
    assert_eq!(choice.current_value(), "cpu");
    assert_eq!(choice.resolve().0, LandmarkerPlan::Cpu);
    assert_eq!(choice.setting_override(), Some("cpu"));
    let err = choice.select("auto").unwrap_err();
    assert!(err.contains("gpu.landmarker"), "{err}");
    assert_eq!(choice.current_value(), "cpu");
}

#[test]
fn resolved_label_reports_the_actual_provider_and_fallback() {
    assert_eq!(
        resolved_label("auto", "DirectML on gpu 0 (AMD Radeon RX 7600)"),
        ("Auto (DirectML)".into(), false)
    );
    assert_eq!(resolved_label("auto", "CPU"), ("Auto (CPU)".into(), false));
    assert_eq!(
        resolved_label("directml:0", "DirectML on gpu 0 (AMD)"),
        ("DirectML".into(), false)
    );
    assert_eq!(resolved_label("cpu", "CPU"), ("CPU".into(), false));
    // A pinned CUDA request that fell back to CPU is marked.
    assert_eq!(
        resolved_label("cuda:0", "CPU"),
        ("CUDA → CPU (fallback)".into(), true)
    );
}
