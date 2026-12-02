use crate::gpu;

pub(super) const DEFAULT_CAMERA_WIDTH: u32 = 640;
pub(super) const DEFAULT_CAMERA_HEIGHT: u32 = 480;
/// Cap for uploaded texture atlases: 8192 keeps common 8K atlases at full size;
/// lower it to trade edge detail for less memory.
pub(super) const DEFAULT_MAX_TEXTURE_DIM: u32 = 8192;

/// Where the face landmarker should run, as requested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LandmarkerTarget {
    Auto,
    Cpu,
    /// `cuda` (no index) or `cuda:<i>` where `<i>` is the i-th NVIDIA GPU.
    Cuda(Option<usize>),
    /// `directml`/`dml` or `:--list-gpus index`.
    DirectMl(Option<usize>),
    /// A GPU name substring: pick the best provider for that GPU.
    Name(String),
}

/// Resolved, verified intent for the landmarker. Built from `LandmarkerTarget`
/// plus the real hardware inventory, see `ort::ep`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LandmarkerPlan {
    Auto,
    Gpu { ep: gpu::EpKind, gpu: usize },
    Cpu,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraSetup {
    pub index: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub format: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub model_path: Option<String>,
    pub character_id: Option<String>,
    pub landmarker_id: Option<String>,
    /// `model`: selected face model relative to `assets/model`.
    pub model: Option<String>,
    /// `character.assets_root`: explicit asset root, kept byte-for-byte.
    pub assets_root: Option<String>,
    /// `gpu.render`: index into the `--list-gpus` table.
    pub render_gpu: Option<usize>,
    pub landmarker: LandmarkerTarget,
    pub camera: CameraSetup,
    /// The default index cannot distinguish absence from explicit camera 0.
    pub camera_requested: bool,
    pub no_camera: bool,
    pub no_infer: bool,
    pub profile: bool,
    /// `gpu.max_texture_dim`: texture atlas cap in px (8192 disables the downscale).
    pub max_texture_dim: u32,
}
