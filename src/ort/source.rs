use std::time::Instant;

use crate::config::CameraSetup;

/// Plain description of the modes a device reports, sorted best first.
fn modes_from(formats: Vec<nokhwa::utils::CameraFormat>) -> Vec<ModeInfo> {
    let mut formats: Vec<_> = formats
        .into_iter()
        .filter(|format| format.frame_rate() >= 10)
        .collect();
    formats.sort_by_key(|format| {
        (
            std::cmp::Reverse(format.frame_rate()),
            format.resolution().width().abs_diff(640) + format.resolution().height().abs_diff(480),
            format.format().to_string(),
        )
    });
    let mut seen = std::collections::HashSet::new();
    formats
        .into_iter()
        .filter_map(|format| {
            let width = format.resolution().width();
            let height = format.resolution().height();
            let fps = format.frame_rate();
            let name = format.format().to_string();
            seen.insert((width, height, fps, name.clone()))
                .then(|| ModeInfo {
                    width,
                    height,
                    fps,
                    label: format!("{width}×{height} @ {fps} fps · {name}"),
                    format: name,
                })
        })
        .take(24)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub index: u32,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Rgba8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeInfo {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub format: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub pixels: PixelFormat,
    pub capture_format: String,
}

#[derive(Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: PixelFormat,
    pub sequence: u64,
    pub timestamp: Instant,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct StartRequest {
    pub index: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub format: String,
}

pub trait CameraSource {
    fn list_devices(&mut self) -> Result<Vec<DeviceInfo>, String>;
    /// Called only on the camera owner thread while no stream is active.
    fn list_modes(&mut self, _index: u32) -> Result<Vec<ModeInfo>, String> {
        Ok(Vec::new())
    }
    fn open(&mut self, request: StartRequest) -> Result<(DeviceInfo, Format), String>;
    fn next_frame(&mut self) -> Result<Frame, String>;
    fn close(&mut self);
}

#[derive(Default)]
pub struct RealCamera {
    camera: Option<nokhwa::Camera>,
    /// Discovered once per device so the mode list stays readable while running.
    modes: std::collections::HashMap<u32, Vec<ModeInfo>>,
    sequence: u64,
}

pub struct FootageCamera {
    frames: Vec<Vec<u8>>,
    width: u32,
    height: u32,
    sequence: u64,
    index: usize,
}

impl FootageCamera {
    pub fn from_sequence(paths: &[std::path::PathBuf]) -> Result<Self, String> {
        let mut frames = Vec::new();
        let mut size = None;
        for path in paths {
            let image = image::open(path)
                .map_err(|error| format!("failed to open footage {}: {error}", path.display()))?
                .to_rgba8();
            let dimensions = image.dimensions();
            if let Some(previous) = size {
                if previous != dimensions {
                    return Err(format!("footage {} has a different size", path.display()));
                }
            } else {
                size = Some(dimensions);
            }
            // One source image per source frame; repeat paths in the sequence
            // when a slower test footage is wanted.
            frames.push(image.as_raw().clone());
        }
        let (width, height) = size.ok_or("no footage frames")?;
        Ok(Self {
            frames,
            width,
            height,
            sequence: 0,
            index: 0,
        })
    }

    pub fn from_image(path: &std::path::Path) -> Result<Self, String> {
        let image = image::open(path)
            .map_err(|error| format!("failed to open footage {}: {error}", path.display()))?
            .to_rgba8();
        let (width, height) = image.dimensions();
        let base = image.into_raw();
        let mut frames = Vec::with_capacity(60);
        for i in 0..60u32 {
            let t = i as f32 / 60.0;
            let dx = (t * std::f32::consts::TAU).sin() * 8.0;
            let dy = (t * std::f32::consts::TAU * 1.3).cos() * 5.0;
            frames.push(shift_rgba(
                &base,
                width,
                height,
                dx.round() as i32,
                dy.round() as i32,
            ));
        }
        Ok(Self {
            frames,
            width,
            height,
            sequence: 0,
            index: 0,
        })
    }
}

fn shift_rgba(src: &[u8], width: u32, height: u32, dx: i32, dy: i32) -> Vec<u8> {
    let mut out = vec![0u8; src.len()];
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            let sx = x - dx;
            let sy = y - dy;
            if sx >= 0 && sx < width as i32 && sy >= 0 && sy < height as i32 {
                let di = ((y as u32 * width + x as u32) * 4) as usize;
                let si = ((sy as u32 * width + sx as u32) * 4) as usize;
                out[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
    }
    out
}

impl CameraSource for FootageCamera {
    fn list_devices(&mut self) -> Result<Vec<DeviceInfo>, String> {
        Ok(vec![DeviceInfo {
            index: 0,
            name: "Footage".into(),
            description: "Image footage".into(),
        }])
    }

    fn open(&mut self, _request: StartRequest) -> Result<(DeviceInfo, Format), String> {
        self.sequence = 0;
        self.index = 0;
        Ok((
            DeviceInfo {
                index: 0,
                name: "Footage".into(),
                description: "Image footage".into(),
            },
            Format {
                width: self.width,
                height: self.height,
                pixels: PixelFormat::Rgba8,
                capture_format: "RGBA".into(),
            },
        ))
    }

    fn next_frame(&mut self) -> Result<Frame, String> {
        if self.frames.is_empty() {
            return Err("no footage".into());
        }
        let rgba = self.frames[self.index].clone();
        self.index = (self.index + 1) % self.frames.len();
        self.sequence += 1;
        std::thread::sleep(std::time::Duration::from_millis(33));
        Ok(Frame {
            width: self.width,
            height: self.height,
            pixels: PixelFormat::Rgba8,
            sequence: self.sequence,
            timestamp: Instant::now(),
            rgba,
        })
    }

    fn close(&mut self) {}
}

pub enum AnyCamera {
    Real(RealCamera),
    Footage(FootageCamera),
}

impl CameraSource for AnyCamera {
    fn list_devices(&mut self) -> Result<Vec<DeviceInfo>, String> {
        match self {
            Self::Real(camera) => camera.list_devices(),
            Self::Footage(camera) => camera.list_devices(),
        }
    }

    fn list_modes(&mut self, index: u32) -> Result<Vec<ModeInfo>, String> {
        match self {
            Self::Real(camera) => camera.list_modes(index),
            Self::Footage(camera) => camera.list_modes(index),
        }
    }

    fn open(&mut self, request: StartRequest) -> Result<(DeviceInfo, Format), String> {
        match self {
            Self::Real(camera) => camera.open(request),
            Self::Footage(camera) => camera.open(request),
        }
    }

    fn next_frame(&mut self) -> Result<Frame, String> {
        match self {
            Self::Real(camera) => camera.next_frame(),
            Self::Footage(camera) => camera.next_frame(),
        }
    }

    fn close(&mut self) {
        match self {
            Self::Real(camera) => camera.close(),
            Self::Footage(camera) => camera.close(),
        }
    }
}

impl CameraSource for RealCamera {
    fn list_modes(&mut self, index: u32) -> Result<Vec<ModeInfo>, String> {
        if let Some(modes) = self.modes.get(&index) {
            return Ok(modes.clone());
        }
        // The running handle can report its formats; a second handle cannot be
        // opened while Media Foundation owns the device.
        if let Some(camera) = self.camera.as_mut() {
            let formats = camera
                .compatible_camera_formats()
                .map_err(|error| error.to_string())?;
            let modes = modes_from(formats);
            self.modes.insert(index, modes.clone());
            return Ok(modes);
        }
        let mut camera = nokhwa::Camera::new(
            nokhwa::utils::CameraIndex::Index(index),
            nokhwa::utils::RequestedFormat::new::<nokhwa::pixel_format::RgbAFormat>(
                nokhwa::utils::RequestedFormatType::None,
            ),
        )
        .map_err(|error| error.to_string())?;
        let formats = camera
            .compatible_camera_formats()
            .map_err(|error| error.to_string())?;
        let modes = modes_from(formats);
        self.modes.insert(index, modes.clone());
        Ok(modes)
    }

    fn list_devices(&mut self) -> Result<Vec<DeviceInfo>, String> {
        nokhwa::query(nokhwa::utils::ApiBackend::Auto)
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|info| {
                Ok(DeviceInfo {
                    index: info.index().as_index().map_err(|error| error.to_string())?,
                    name: info.human_name(),
                    description: info.description().into(),
                })
            })
            .collect()
    }

    fn open(&mut self, request: StartRequest) -> Result<(DeviceInfo, Format), String> {
        self.close();
        let camera = super::camera::open_camera(CameraSetup {
            index: request.index,
            width: request.width,
            height: request.height,
            fps: request.fps,
            format: request.format.clone(),
        })
        .map_err(|error| error.to_string())?;
        let device = DeviceInfo {
            index: request.index,
            name: camera.info().human_name(),
            description: camera.info().description().into(),
        };
        let format = Format {
            width: camera.resolution().width(),
            height: camera.resolution().height(),
            pixels: PixelFormat::Rgba8,
            capture_format: camera.frame_format().to_string(),
        };
        self.sequence = 0;
        self.camera = Some(camera);
        let discovered = (!self.modes.contains_key(&request.index))
            .then(|| {
                self.camera
                    .as_mut()
                    .and_then(|camera| camera.compatible_camera_formats().ok())
            })
            .flatten()
            .map(modes_from);
        if let Some(modes) = discovered {
            self.modes.insert(request.index, modes);
        }
        Ok((device, format))
    }

    fn next_frame(&mut self) -> Result<Frame, String> {
        let camera = self.camera.as_mut().ok_or("camera is stopped")?;
        let buffer = camera.frame().map_err(|error| error.to_string())?;
        let timestamp = Instant::now();
        let image = buffer
            .decode_image::<nokhwa::pixel_format::RgbAFormat>()
            .map_err(|error| error.to_string())?;
        self.sequence += 1;
        Ok(Frame {
            width: image.width(),
            height: image.height(),
            pixels: PixelFormat::Rgba8,
            sequence: self.sequence,
            timestamp,
            rgba: image.into_raw(),
        })
    }

    fn close(&mut self) {
        // Drop releases Media Foundation resources; stop_stream alone does not.
        drop(self.camera.take());
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    #[derive(Default)]
    pub struct State {
        pub opens: usize,
        pub closes: usize,
        pub closed: bool,
        pub reads: usize,
        pub permits: usize,
        pub open_error: Option<String>,
        pub read_error: Option<(usize, String)>,
        pub delay: Duration,
    }

    #[derive(Clone, Default)]
    pub struct Control(pub Arc<(Mutex<State>, Condvar)>);

    impl Control {
        pub fn update(&self, f: impl FnOnce(&mut State)) {
            f(&mut self.0.0.lock().unwrap());
            self.0.1.notify_all();
        }

        pub fn wait(&self, condition: impl Fn(&State) -> bool) {
            let state = self.0.0.lock().unwrap();
            let (state, timeout) = self
                .0
                .1
                .wait_timeout_while(state, Duration::from_millis(500), |state| !condition(state))
                .unwrap();
            assert!(
                !timeout.timed_out() || condition(&state),
                "fake camera wait timed out"
            );
        }
    }

    pub struct FakeCamera {
        pub control: Control,
        opened: bool,
        sequence: u64,
    }

    impl FakeCamera {
        pub fn new(control: Control) -> Self {
            Self {
                control,
                opened: false,
                sequence: 0,
            }
        }
    }

    impl CameraSource for FakeCamera {
        fn list_devices(&mut self) -> Result<Vec<DeviceInfo>, String> {
            Ok(vec![DeviceInfo {
                index: 0,
                name: "Synthetic".into(),
                description: "Test camera".into(),
            }])
        }

        fn open(&mut self, request: StartRequest) -> Result<(DeviceInfo, Format), String> {
            self.close();
            let mut state = self.control.0.0.lock().unwrap();
            if let Some(error) = &state.open_error {
                return Err(error.clone());
            }
            state.opens += 1;
            state.closed = false;
            self.opened = true;
            self.sequence = 0;
            self.control.0.1.notify_all();
            Ok((
                DeviceInfo {
                    index: request.index,
                    name: "Synthetic".into(),
                    description: "Test camera".into(),
                },
                Format {
                    width: 2,
                    height: 2,
                    pixels: PixelFormat::Rgba8,
                    capture_format: "RGBA".into(),
                },
            ))
        }

        fn next_frame(&mut self) -> Result<Frame, String> {
            if !self.opened {
                return Err("camera is stopped".into());
            }
            let mut state = self.control.0.0.lock().unwrap();
            state.reads += 1;
            self.control.0.1.notify_all();
            while state.permits == 0 {
                state = self.control.0.1.wait(state).unwrap();
            }
            state.permits -= 1;
            let error = state
                .read_error
                .as_ref()
                .filter(|(read, _)| state.reads >= *read)
                .map(|(_, error)| error.clone());
            let delay = state.delay;
            drop(state);
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
            if let Some(error) = error {
                return Err(error);
            }
            self.sequence += 1;
            Ok(Frame {
                width: 2,
                height: 2,
                pixels: PixelFormat::Rgba8,
                sequence: self.sequence,
                timestamp: Instant::now(),
                rgba: vec![self.sequence as u8; 16],
            })
        }

        fn close(&mut self) {
            if self.opened {
                self.opened = false;
                self.control.update(|state| {
                    state.closes += 1;
                    state.closed = true;
                });
            }
        }
    }

    impl Drop for FakeCamera {
        fn drop(&mut self) {
            self.close();
        }
    }
}
