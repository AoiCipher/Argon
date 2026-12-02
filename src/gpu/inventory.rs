/// One physical adapter. `index` is the stable id used by settings and `--list-gpus`.
#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub index: usize,
    pub name: String,
    /// PCI vendor id, low 16 bits significant.
    pub vendor_id: u32,
    pub device_id: u32,
    /// Dedicated video memory; 0 when the platform does not report it.
    pub vram_bytes: u64,
    pub integrated: bool,
    /// WARP / software rasterizer: never a candidate for anything.
    pub software: bool,
    /// Position among NVIDIA-only adapters, i.e. the index CUDA sees (CUDA only
    /// enumerates NVIDIA devices).
    pub nvidia_ordinal: Option<usize>,
}

impl GpuInfo {
    pub fn is_nvidia(&self) -> bool {
        self.vendor_id & 0xFFFF == VENDOR_NVIDIA
    }
    /// Adapters an execution provider can actually run on.
    pub fn usable(&self) -> bool {
        !self.software
    }
}

pub const VENDOR_NVIDIA: u32 = 0x10DE;
/// Both PCI ids belong to AMD (0x1002 = ATI/Radeon GPUs, 0x1022 = AMD chips);
/// DXGI reports 0x1002 for Radeon adapters.
pub const VENDOR_AMD: u32 = 0x1002;
pub const VENDOR_AMD_LEGACY: u32 = 0x1022;
pub const VENDOR_INTEL: u32 = 0x8086;

/// Known wgpu types override memory sizes; unmatched adapters retain the legacy VRAM fallback.
/// `VirtualGpu` and `Other` rank as non-integrated, alongside discrete GPUs.
pub(super) fn is_integrated(
    _vendor_id: u32,
    device_type: Option<wgpu::DeviceType>,
    dedicated_vram: u64,
    _shared_vram: u64,
) -> bool {
    match device_type {
        Some(device_type) => device_type == wgpu::DeviceType::IntegratedGpu,
        None => dedicated_vram != 0 && dedicated_vram < 512 << 20,
    }
}

/// Conflicting types for one PCI model are ambiguous and must use the VRAM fallback.
#[cfg(any(target_os = "windows", test))]
pub(super) fn matching_device_type(
    vendor_id: u32,
    device_id: u32,
    adapters: &[wgpu::AdapterInfo],
) -> Option<wgpu::DeviceType> {
    let mut matches = adapters
        .iter()
        .filter(|info| {
            (info.vendor & 0xFFFF, info.device & 0xFFFF) == (vendor_id & 0xFFFF, device_id & 0xFFFF)
        })
        .map(|info| info.device_type);
    let first = matches.next()?;
    matches
        .all(|device_type| device_type == first)
        .then_some(first)
}

/// An EP choice to try, in ranked order. `gpu` is `--list-gpus` index when known;
/// `device_id` is what the EP itself is told to use (its own numbering).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub ep: EpKind,
    pub gpu: Option<usize>,
    pub device_id: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpKind {
    Cuda,
    DirectMl,
    CoreMl,
    Cpu,
}

impl EpKind {
    pub fn label(self) -> &'static str {
        match self {
            EpKind::Cuda => "CUDA",
            EpKind::DirectMl => "DirectML",
            EpKind::CoreMl => "CoreML",
            EpKind::Cpu => "CPU",
        }
    }
}
