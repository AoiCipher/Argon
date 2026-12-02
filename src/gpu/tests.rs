use super::inventory::{is_integrated, matching_device_type};
use super::table::truncate;
use super::*;

fn adapter_info(vendor: u32, device: u32, name: &str) -> wgpu::AdapterInfo {
    wgpu::AdapterInfo {
        name: name.to_string(),
        vendor,
        device,
        device_type: wgpu::DeviceType::DiscreteGpu,
        device_pci_bus_id: String::new(),
        driver: String::new(),
        driver_info: String::new(),
        backend: wgpu::Backend::Dx12,
        subgroup_min_size: 32,
        subgroup_max_size: 32,
        transient_saves_memory: false,
    }
}

#[test]
fn conflicting_pci_device_types_use_vram_fallback() {
    let mut integrated = adapter_info(VENDOR_AMD, 0x1234, "Integrated");
    integrated.device_type = wgpu::DeviceType::IntegratedGpu;
    let discrete = adapter_info(0x10000 | VENDOR_AMD, 0x11234, "Discrete");
    for adapters in [
        vec![integrated.clone(), discrete.clone()],
        vec![discrete, integrated],
    ] {
        let device_type = matching_device_type(VENDOR_AMD, 0x1234, &adapters);
        assert_eq!(device_type, None);
        assert!(is_integrated(VENDOR_AMD, device_type, 256 << 20, 16 << 30));
        assert!(!is_integrated(VENDOR_AMD, device_type, 8 << 30, 16 << 30));
    }
}

#[test]
fn matching_device_types_require_pci_match_and_agreement() {
    let mut unrelated = adapter_info(VENDOR_INTEL, 0x1234, "Unrelated");
    unrelated.device_type = wgpu::DeviceType::IntegratedGpu;
    let matching = adapter_info(VENDOR_AMD, 0x1234, "Matching");
    assert_eq!(matching_device_type(VENDOR_AMD, 0x1234, &[]), None);
    assert_eq!(
        matching_device_type(VENDOR_AMD, 0x1234, std::slice::from_ref(&unrelated)),
        None,
    );
    assert_eq!(
        matching_device_type(VENDOR_AMD, 0x1234, &[unrelated, matching.clone(), matching],),
        Some(wgpu::DeviceType::DiscreteGpu),
    );
}

#[test]
fn integrated_device_type_overrides_large_vram_carveout() {
    assert!(is_integrated(
        VENDOR_AMD,
        Some(wgpu::DeviceType::IntegratedGpu),
        8 << 30,
        16 << 30,
    ));
}

#[test]
fn classification_uses_known_device_types() {
    use wgpu::DeviceType::{Cpu, DiscreteGpu, IntegratedGpu, Other, VirtualGpu};

    for (vendor, device_type, dedicated, shared, expected) in [
        (VENDOR_AMD, IntegratedGpu, 256 << 20, 16 << 30, true),
        (VENDOR_NVIDIA, DiscreteGpu, 4 << 30, 8 << 30, false),
        (VENDOR_INTEL, IntegratedGpu, 0, 8 << 30, true),
        (VENDOR_INTEL, DiscreteGpu, 256 << 20, 8 << 30, false),
        (VENDOR_AMD, VirtualGpu, 256 << 20, 8 << 30, false),
        (VENDOR_AMD, Cpu, 256 << 20, 8 << 30, false),
        (VENDOR_AMD, Other, 256 << 20, 8 << 30, false),
    ] {
        assert_eq!(
            is_integrated(vendor, Some(device_type), dedicated, shared),
            expected,
            "vendor {vendor:#x}, type {device_type:?}",
        );
    }
}

#[test]
fn unmatched_adapter_uses_legacy_vram_fallback() {
    for vendor in [VENDOR_AMD, VENDOR_NVIDIA, VENDOR_INTEL] {
        for (dedicated, expected) in [
            (0, false),
            (256 << 20, true),
            (512 << 20, false),
            (8 << 30, false),
        ] {
            assert_eq!(
                is_integrated(vendor, None, dedicated, 16 << 30),
                expected,
                "unmatched vendor {vendor:#x}, dedicated {dedicated}",
            );
        }
    }
}

fn mock(index: usize, name: &str, vendor_id: u32, vram_gib: u64, software: bool) -> GpuInfo {
    GpuInfo {
        index,
        name: name.to_string(),
        vendor_id,
        device_id: 0x1234 + index as u32,
        vram_bytes: vram_gib << 30,
        integrated: vram_gib != 0 && vram_gib < 1,
        software,
        nvidia_ordinal: None,
    }
}

/// Fill in CUDA ordinals the way `detect` does, so tests describe hardware
/// rather than the bookkeeping.
fn with_nvidia_ordinals(mut gpus: Vec<GpuInfo>) -> Vec<GpuInfo> {
    let mut n = 0;
    for gpu in &mut gpus {
        if !gpu.software && gpu.is_nvidia() {
            gpu.nvidia_ordinal = Some(n);
            n += 1;
        }
    }
    gpus
}

fn ep_seq(candidates: &[Candidate]) -> Vec<(EpKind, Option<usize>)> {
    candidates.iter().map(|c| (c.ep, c.gpu)).collect()
}

#[cfg(target_os = "windows")]
#[test]
fn local_provider_ranks_discrete_before_integrated_then_by_vram() {
    let mut gpus = vec![
        mock(0, "AMD APU", VENDOR_AMD, 16, false),
        mock(1, "Discrete 4 GiB", VENDOR_AMD, 4, false),
        mock(2, "Discrete 8 GiB", VENDOR_AMD, 8, false),
    ];
    for gpu in &mut gpus {
        let device_type = if gpu.index == 0 {
            wgpu::DeviceType::IntegratedGpu
        } else {
            wgpu::DeviceType::DiscreteGpu
        };
        gpu.integrated = is_integrated(gpu.vendor_id, Some(device_type), gpu.vram_bytes, 16 << 30);
    }
    let ranked = rank_candidates(&gpus);
    let indexes: Vec<_> = ranked
        .iter()
        .filter(|c| c.ep == EpKind::DirectMl)
        .map(|c| c.gpu.unwrap())
        .collect();
    assert_eq!(indexes, vec![2, 1, 0]);
}

#[cfg(target_os = "windows")]
#[test]
fn virtual_and_other_rank_as_non_integrated_by_vram() {
    let mut gpus = vec![
        mock(0, "Integrated", VENDOR_AMD, 16, false),
        mock(1, "Virtual", VENDOR_AMD, 2, false),
        mock(2, "Other", VENDOR_AMD, 4, false),
        mock(3, "Discrete", VENDOR_AMD, 3, false),
    ];
    for (gpu, device_type) in gpus.iter_mut().zip([
        wgpu::DeviceType::IntegratedGpu,
        wgpu::DeviceType::VirtualGpu,
        wgpu::DeviceType::Other,
        wgpu::DeviceType::DiscreteGpu,
    ]) {
        gpu.integrated = is_integrated(gpu.vendor_id, Some(device_type), gpu.vram_bytes, 0);
    }
    assert!(!gpus[1].integrated);
    assert!(!gpus[2].integrated);
    let indexes: Vec<_> = rank_candidates(&gpus)
        .iter()
        .filter(|candidate| candidate.ep == EpKind::DirectMl)
        .map(|candidate| candidate.gpu.unwrap())
        .collect();
    assert_eq!(indexes, vec![2, 3, 1, 0]);
}

#[test]
fn nvidia_plus_integrated_prefers_cuda_then_discrete_gpu() {
    let gpus = with_nvidia_ordinals(vec![
        mock(0, "Intel UHD 630", VENDOR_INTEL, 0, false),
        mock(1, "NVIDIA GeForce RTX 3060", VENDOR_NVIDIA, 12, false),
    ]);
    let got = rank_candidates(&gpus);
    assert_eq!(got[0].ep, EpKind::Cuda);
    assert_eq!(got[0].device_id, 0);
    assert_eq!(got.last().unwrap().ep, EpKind::Cpu);
    let _gpu_eps: Vec<_> = got
        .iter()
        .filter(|c| c.ep != EpKind::Cuda && c.ep != EpKind::Cpu)
        .map(|c| (c.ep, c.gpu.unwrap()))
        .collect();
    #[cfg(target_os = "windows")]
    assert_eq!(_gpu_eps, vec![(EpKind::DirectMl, 1), (EpKind::DirectMl, 0)]);
    // The Linux ort build has no local GPU EP: CUDA + CPU only.
    #[cfg(target_os = "linux")]
    assert!(_gpu_eps.is_empty());
}

#[test]
fn amd_only_has_no_cuda_candidate() {
    let gpus = with_nvidia_ordinals(vec![
        mock(0, "AMD Radeon RX 7600", VENDOR_AMD, 8, false),
        mock(1, "AMD Ryzen Graphics", VENDOR_AMD, 0, false),
    ]);
    let got = rank_candidates(&gpus);
    assert!(!got.iter().any(|c| c.ep == EpKind::Cuda));
    assert_eq!(got.last().unwrap().ep, EpKind::Cpu);
}

#[test]
fn intel_only_offers_no_cuda() {
    let gpus = with_nvidia_ordinals(vec![mock(0, "Intel Arc A750", VENDOR_INTEL, 8, false)]);
    assert!(!rank_candidates(&gpus).iter().any(|c| c.ep == EpKind::Cuda));
}

#[test]
fn empty_inventory_is_cpu_only() {
    assert_eq!(ep_seq(&rank_candidates(&[])), vec![(EpKind::Cpu, None)]);
}

#[test]
fn software_adapters_are_never_gpu_candidates() {
    let gpus = with_nvidia_ordinals(vec![
        mock(0, "Microsoft Basic Render Driver", VENDOR_INTEL, 0, true),
        mock(1, "AMD Radeon RX 7600", VENDOR_AMD, 8, false),
    ]);
    let candidates = rank_candidates(&gpus);
    assert!(
        candidates
            .iter()
            .filter(|c| c.ep != EpKind::Cpu)
            .all(|c| c.gpu != Some(0)),
        "software adapter must not be an EP candidate"
    );
    assert!(by_index(&gpus, 0).unwrap_err().contains("software adapter"));
}

#[test]
fn nvidia_ordinal_survives_a_leading_integrated_gpu() {
    let gpus = with_nvidia_ordinals(vec![
        mock(0, "Intel UHD 630", VENDOR_INTEL, 0, false),
        mock(1, "NVIDIA RTX 3060", VENDOR_NVIDIA, 12, false),
    ]);
    assert_eq!(gpus[1].nvidia_ordinal, Some(0));
    assert_eq!(by_cuda_ordinal(&gpus, 0).unwrap().index, 1);
    assert_eq!(by_index(&gpus, 1).unwrap().index, 1);
}

#[test]
fn lookups_reject_bad_requests_with_messages() {
    let gpus = with_nvidia_ordinals(vec![
        mock(0, "AMD Radeon RX 7600", VENDOR_AMD, 8, false),
        mock(1, "NVIDIA GeForce RTX 3060", VENDOR_NVIDIA, 12, false),
    ]);
    assert!(by_index(&gpus, 9).unwrap_err().contains("not a GPU"));
    assert!(by_name(&gpus, "rtx").unwrap().is_nvidia());
    assert!(by_name(&gpus, "RTX 3060").unwrap().is_nvidia());
    assert!(by_name(&gpus, "geforce").unwrap().is_nvidia());
    assert!(by_name(&gpus, "r").unwrap_err().contains("matches 2 GPUs"));
    assert!(
        by_name(&gpus, "mali")
            .unwrap_err()
            .contains("no GPU name matches")
    );
    assert!(by_name(&gpus, "  ").unwrap_err().contains("empty GPU name"));
    assert!(
        by_cuda_ordinal(&gpus, 3)
            .unwrap_err()
            .contains("does not exist")
    );
}

#[test]
fn truncate_ascii_matches_byte_slice_exactly() {
    assert_eq!(
        truncate("NVIDIA GeForce RTX 3060", 29),
        "NVIDIA GeForce RTX 3060"
    );
    assert_eq!(truncate("NVIDIA GeForce RTX 3060", 10), "NVIDIA Ge…");
    assert_eq!(truncate("123456789", 9), "123456789");
    assert_eq!(truncate("1234567890", 9), "12345678…");
}

#[test]
fn truncate_multibyte_lands_on_a_char_boundary() {
    assert_eq!(truncate("日本語テスト", 7), "日本…");
    assert_eq!(truncate("日本語テスト", 6), "日…");
    assert_eq!(truncate("日本語", 9), "日本語");
    assert_eq!(truncate("日本語テスト", 100), "日本語テスト");
    assert_eq!(truncate("😀😀😀", 5), "😀…");
}

#[test]
fn truncate_zero_width_and_boundary_width_are_safe() {
    assert_eq!(truncate("anything", 0), "anything");
    assert_eq!(truncate("日本語", 0), "日本語");
    assert_eq!(truncate("", 0), "");
    assert_eq!(truncate("", 5), "");
    assert_eq!(truncate("abc", 1), "…");
}

#[test]
fn wgpu_matching_uses_pci_ids_not_index() {
    let gpus = with_nvidia_ordinals(vec![
        mock(0, "AMD Radeon RX 7600", VENDOR_AMD, 8, false),
        mock(1, "NVIDIA GeForce RTX 3060", VENDOR_NVIDIA, 12, false),
    ]);
    // wgpu lists them in the opposite order to DXGI (device ids match mock).
    let adapters = vec![
        adapter_info(VENDOR_NVIDIA, 0x1235, "RTX 3060"),
        adapter_info(VENDOR_AMD, 0x1234, "RX 7600"),
    ];
    assert_eq!(find_wgpu_match(&gpus, 1, &adapters).unwrap(), 0);
    assert_eq!(find_wgpu_match(&gpus, 0, &adapters).unwrap(), 1);
    assert!(
        find_wgpu_match(&gpus, 1, &[adapter_info(VENDOR_AMD, 0x1234, "RX 7600")])
            .unwrap_err()
            .contains("not available to the renderer")
    );
}
