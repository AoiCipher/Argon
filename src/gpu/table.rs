use crate::cli;

use super::inventory::{
    EpKind, GpuInfo, VENDOR_AMD, VENDOR_AMD_LEGACY, VENDOR_INTEL, VENDOR_NVIDIA,
};

/// Vendor id -> short label for `--list-gpus`.
fn vendor_label(vendor_id: u32) -> &'static str {
    match vendor_id & 0xFFFF {
        VENDOR_NVIDIA => "NVIDIA",
        VENDOR_AMD | VENDOR_AMD_LEGACY => "AMD",
        VENDOR_INTEL => "Intel",
        _ => "other",
    }
}

/// Which EPs this machine could run this GPU on.
fn usable_eps(gpu: &GpuInfo) -> Vec<&'static str> {
    let mut eps = Vec::new();
    if gpu.usable() {
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        if gpu.is_nvidia() {
            eps.push(EpKind::Cuda.label());
        }
        #[cfg(target_os = "windows")]
        eps.push(EpKind::DirectMl.label());
        #[cfg(target_os = "macos")]
        eps.push(EpKind::CoreMl.label());
    }
    eps
}

/// The `--list-gpus` table: tells the user which index to pass to a setting.
pub fn print_table(gpus: &[GpuInfo]) {
    cli!(
        "index  name                          vendor        VRAM    type        dml  cuda  providers"
    );
    for gpu in gpus {
        let vram = if gpu.vram_bytes == 0 {
            "-".to_string()
        } else {
            format!("{:.1} GiB", gpu.vram_bytes as f64 / (1 << 30) as f64)
        };
        let kind = if gpu.software {
            "software"
        } else if gpu.integrated {
            "integrated"
        } else {
            "discrete"
        };
        let dml = match () {
            _ if gpu.software => "-".to_string(),
            _ if !cfg!(target_os = "windows") => "-".to_string(),
            _ => gpu.index.to_string(),
        };
        let cuda = gpu
            .nvidia_ordinal
            .map(|o| o.to_string())
            .unwrap_or_else(|| "-".to_string());
        let eps = usable_eps(gpu);
        let eps = if eps.is_empty() {
            "none".to_string()
        } else {
            eps.join(",")
        };
        cli!(
            "{:<6} {:<29} {:<13} {:<7} {:<11} {:<4} {:<5} {}",
            gpu.index,
            truncate(&gpu.name, 29),
            format!(
                "{:#06x} {}",
                gpu.vendor_id & 0xFFFF,
                vendor_label(gpu.vendor_id)
            ),
            vram,
            kind,
            dml,
            cuda,
            eps,
        );
    }
    cli!(
        "cpu    host CPU                                                   always available for inference"
    );
    cli!(
        "settings: gpu.render / gpu.landmarker use the index column; cuda:<i> uses the cuda column."
    );
}

pub(super) fn truncate(s: &str, width: usize) -> String {
    if width == 0 || s.len() <= width {
        s.to_string()
    } else {
        format!("{}…", &s[..s.floor_char_boundary(width - 1)])
    }
}
