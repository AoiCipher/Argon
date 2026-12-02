use super::inventory::{Candidate, EpKind, GpuInfo};

/// Ranked EP candidates built from the hardware list, no fixed order anywhere.
/// Pure function of the inventory so it can be unit-tested with mocked lists.
pub fn rank_candidates(gpus: &[GpuInfo]) -> Vec<Candidate> {
    let real: Vec<&GpuInfo> = gpus.iter().filter(|g| g.usable()).collect();
    let mut out = Vec::new();

    // shortcut: assumes CUDA and DXGI PCI order match; use LUID matching if they diverge.
    out.extend(real.iter().copied().find(|g| g.is_nvidia()).and_then(|nv| {
        nv.nvidia_ordinal.map(|ordinal| Candidate {
            ep: EpKind::Cuda,
            gpu: Some(nv.index),
            device_id: ordinal as i32,
        })
    }));

    // The Linux ort build has CUDA but no local GPU provider.
    #[cfg(target_os = "windows")]
    let local_ep = Some(EpKind::DirectMl);
    #[cfg(target_os = "macos")]
    let local_ep = Some(EpKind::CoreMl);
    #[cfg(target_os = "linux")]
    let local_ep: Option<EpKind> = None;
    if let Some(local_ep) = local_ep {
        let mut ordered = real;
        ordered.sort_by_key(|g| (g.integrated, std::cmp::Reverse(g.vram_bytes)));
        // CoreML has no device selector, and on Apple silicon there is one GPU.
        #[cfg(target_os = "macos")]
        ordered.truncate(1);
        for gpu in ordered {
            // CoreML has no device selector; other EPs are addressed by adapter index.
            let device_id = if local_ep == EpKind::CoreMl {
                0
            } else {
                gpu.index as i32
            };
            out.push(Candidate {
                ep: local_ep,
                gpu: Some(gpu.index),
                device_id,
            });
        }
    }

    out.push(Candidate {
        ep: EpKind::Cpu,
        gpu: None,
        device_id: 0,
    });
    out
}

/// Look up a `--list-gpus` index. Every failure is a message for the user, not a panic.
pub fn by_index(gpus: &[GpuInfo], index: usize) -> Result<&GpuInfo, String> {
    let gpu = gpus.iter().find(|g| g.index == index).ok_or_else(|| {
        format!("gpu index {index} is not a GPU on this machine (see --list-gpus)")
    })?;
    if !gpu.usable() {
        return Err(format!(
            "gpu {index} ({}) is a software adapter, not real hardware",
            gpu.name
        ));
    }
    Ok(gpu)
}

/// Resolve a case-insensitive GPU name substring. Ambiguity is an error: the
/// user asked for one GPU and we refuse to guess between several.
pub fn by_name<'a>(gpus: &'a [GpuInfo], needle: &str) -> Result<&'a GpuInfo, String> {
    let needle = needle.trim().to_lowercase();
    if needle.is_empty() {
        return Err("empty GPU name".to_string());
    }
    let matches: Vec<&GpuInfo> = gpus
        .iter()
        .filter(|g| g.usable() && g.name.to_lowercase().contains(&needle))
        .collect();
    match matches.len() {
        0 => Err(format!(
            "no GPU name matches \"{needle}\" (see --list-gpus for what is installed)"
        )),
        1 => Ok(matches[0]),
        n => Err(format!(
            "GPU name \"{needle}\" matches {n} GPUs: {}; name one exactly",
            matches
                .iter()
                .map(|g| format!("{} ({})", g.name, g.index))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The i-th NVIDIA GPU, in CUDA's own numbering.
pub fn by_cuda_ordinal(gpus: &[GpuInfo], ordinal: usize) -> Result<&GpuInfo, String> {
    gpus.iter()
        .find(|g| g.nvidia_ordinal == Some(ordinal))
        .ok_or_else(|| {
            let n = gpus.iter().filter(|g| g.nvidia_ordinal.is_some()).count();
            if n == 0 {
                "no NVIDIA GPU is present".to_string()
            } else {
                format!("cuda device {ordinal} does not exist (this machine has {n} NVIDIA GPU(s))")
            }
        })
}

/// Map a `--list-gpus` entry onto a wgpu adapter by PCI ids, never by raw index
/// (wgpu, DXGI and DirectML each order adapters their own way). Returns the
/// index within `adapters`.
pub fn find_wgpu_match(
    gpus: &[GpuInfo],
    index: usize,
    adapters: &[wgpu::AdapterInfo],
) -> Result<usize, String> {
    let gpu = by_index(gpus, index)?;
    let want = (gpu.vendor_id & 0xFFFF, gpu.device_id & 0xFFFF);
    let hits: Vec<usize> = adapters
        .iter()
        .enumerate()
        .filter(|(_, info)| (info.vendor & 0xFFFF, info.device & 0xFFFF) == want)
        .map(|(i, _)| i)
        .collect();
    match hits.len() {
        0 => Err(format!(
            "gpu {} ({}) is not available to the renderer (no wgpu adapter for it)",
            gpu.index, gpu.name
        )),
        // shortcut: two identical models (same vendor+device id) cannot be told
        // apart without a LUID match; take the first and say so.
        1 => Ok(hits[0]),
        n => {
            crate::diag!(
                "render gpu: {n} adapters match gpu {} ({}); using the first",
                gpu.index,
                gpu.name
            );
            Ok(hits[0])
        }
    }
}
