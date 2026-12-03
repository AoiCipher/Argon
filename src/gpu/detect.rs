#[cfg(target_os = "windows")]
use super::inventory::matching_device_type;
use super::inventory::{GpuInfo, VENDOR_NVIDIA, is_integrated};

/// Enumerate what is really installed.
#[cfg(target_os = "windows")]
pub fn detect() -> Vec<GpuInfo> {
    let mut gpus = Vec::new();
    let Ok(factory) = (unsafe {
        windows::Win32::Graphics::Dxgi::CreateDXGIFactory1::<
            windows::Win32::Graphics::Dxgi::IDXGIFactory1,
        >()
    }) else {
        crate::diag!("gpu: DXGI factory unavailable, falling back to wgpu enumeration");
        return detect_via_wgpu();
    };
    let adapter_infos = wgpu_adapter_infos();
    let mut nvidia_seen = 0usize;
    for raw in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(raw) }) else {
            break;
        };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let index = raw as usize;
        let software =
            desc.Flags & windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
        let vram = desc.DedicatedVideoMemory as u64;
        let device_type = matching_device_type(desc.VendorId, desc.DeviceId, &adapter_infos);
        if !software && desc.VendorId & 0xFFFF == VENDOR_NVIDIA {
            let ordinal = Some(nvidia_seen);
            nvidia_seen += 1;
            gpus.push(describe(index, &desc, vram, software, ordinal, device_type));
        } else {
            gpus.push(describe(index, &desc, vram, software, None, device_type));
        }
    }
    gpus
}

#[cfg(target_os = "windows")]
fn describe(
    index: usize,
    desc: &windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_DESC1,
    vram: u64,
    software: bool,
    nvidia_ordinal: Option<usize>,
    device_type: Option<wgpu::DeviceType>,
) -> GpuInfo {
    let end = desc
        .Description
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(desc.Description.len());
    let name = String::from_utf16_lossy(&desc.Description[..end])
        .trim()
        .to_string();
    GpuInfo {
        index,
        name,
        vendor_id: desc.VendorId,
        device_id: desc.DeviceId,
        vram_bytes: vram,
        integrated: is_integrated(
            desc.VendorId,
            device_type,
            vram,
            desc.SharedSystemMemory as u64,
        ),
        software,
        nvidia_ordinal,
    }
}

#[cfg(not(target_os = "windows"))]
pub fn detect() -> Vec<GpuInfo> {
    detect_via_wgpu()
}

fn wgpu_adapter_infos() -> Vec<wgpu::AdapterInfo> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::PRIMARY,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY));
    adapters.iter().map(|adapter| adapter.get_info()).collect()
}

/// Non-Windows (and Windows' last resort): ask wgpu what it sees.
fn detect_via_wgpu() -> Vec<GpuInfo> {
    let adapters = wgpu_adapter_infos();
    let mut gpus = Vec::new();
    let mut nvidia_seen = 0usize;
    for (index, info) in adapters.iter().enumerate() {
        let software = info.device_type == wgpu::DeviceType::Cpu
            || info.name.to_lowercase().contains("warp")
            || info.name.to_lowercase().contains("lavapipe");
        let nvidia = info.vendor & 0xFFFF == VENDOR_NVIDIA;
        let ordinal = if nvidia && !software {
            let o = Some(nvidia_seen);
            nvidia_seen += 1;
            o
        } else {
            None
        };
        gpus.push(GpuInfo {
            index,
            name: info.name.clone(),
            vendor_id: info.vendor,
            device_id: info.device,
            vram_bytes: 0,
            integrated: is_integrated(info.vendor, Some(info.device_type), 0, 0),
            software,
            nvidia_ordinal: ordinal,
        });
    }
    gpus
}
