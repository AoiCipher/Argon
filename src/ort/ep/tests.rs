use super::*;

#[test]
fn pinned_cuda_candidate_uses_the_nvidia_ordinal() {
    let gpus = vec![
        GpuInfo {
            index: 0,
            name: "Intel UHD".into(),
            vendor_id: gpu::VENDOR_INTEL,
            device_id: 0,
            vram_bytes: 0,
            integrated: true,
            software: false,
            nvidia_ordinal: None,
        },
        GpuInfo {
            index: 1,
            name: "RTX 3060".into(),
            vendor_id: gpu::VENDOR_NVIDIA,
            device_id: 0,
            vram_bytes: 12 << 30,
            integrated: false,
            software: false,
            nvidia_ordinal: Some(0),
        },
    ];
    let candidate = pinned_candidate(&gpus, EpKind::Cuda, 1);
    assert_eq!(candidate.device_id, 0);
    assert_eq!(candidate.gpu, Some(1));
    let dml = pinned_candidate(&gpus, EpKind::DirectMl, 1);
    assert_eq!(dml.device_id, 1);
}

#[test]
fn profile_counts_reads_provider_per_node() {
    let dir = std::env::temp_dir().join(format!("argon-ep-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("profile.json");
    std::fs::write(
        &path,
        r#"{"traceEvents":[
            {"name":"Conv","cat":"Node","args":{"provider":"DmlExecutionProvider"}},
            {"name":"Relu","cat":"Node","args":{"provider":"DmlExecutionProvider"}},
            {"name":"Reshape","cat":"Node","args":{"provider":"CPUExecutionProvider"}},
            {"name":"setup","ph":"M","args":{}}
        ]}"#,
    )
    .unwrap();
    let counts = profile_counts(&path).unwrap();
    assert_eq!(counts.get("DmlExecutionProvider"), Some(&2));
    assert_eq!(counts.get("CPUExecutionProvider"), Some(&1));
    assert!(!path.exists(), "profile file must be deleted after parsing");
    std::fs::remove_dir_all(&dir).ok();
}
