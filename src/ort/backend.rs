use std::error::Error;
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use crate::logging::{Trace, now_ms};
use crate::model::TrackingFrame;

use super::discovery::LandmarkerChoice;
use super::ep;
use super::face::filter::{ChannelFilters, FilterConfig};
use super::face::gates::{GateConfig, GateDecision, TrackingGate};
use super::face::{FaceSolver, SolvedFrame};
use super::runtime;
use super::service;
use super::source;
use super::timing::StageTimers;
pub(super) fn environment() -> Result<&'static ort::environment::Environment, String> {
    static ENVIRONMENT: std::sync::OnceLock<Result<ort::environment::Environment, String>> =
        std::sync::OnceLock::new();
    ENVIRONMENT
        .get_or_init(|| ort::init().build().map_err(|error| error.to_string()))
        .as_ref()
        .map_err(Clone::clone)
}

static CALIBRATION_LOGGED: Once = Once::new();
static FIRST_FRAME_LOGGED: Once = Once::new();

struct SessionInference {
    landmarker: ep::SharedLandmarker,
    label: String,
    no_infer: bool,
    solver: FaceSolver,
    timers: StageTimers,
    gate: TrackingGate,
    gate_config: GateConfig,
    filter: ChannelFilters,
    filter_config: FilterConfig,
    last_infer: Option<Instant>,
    tracking_interval: Option<Duration>,
    trace: Trace,
    landmarks_trace: Trace,
    last_raw: [f32; 12],
    last_neutral: [f32; 12],
    last_filtered: [f32; 12],
    last_eye_ratio: f32,
    last_landmarks: Option<Vec<[f32; 2]>>,
    last: crate::model::TrackingFrame,
}

impl service::Inference for SessionInference {
    fn run(&mut self, frame: &source::Frame) -> SolvedFrame {
        let started = Instant::now();
        let age_us = started
            .saturating_duration_since(frame.timestamp)
            .as_micros()
            .min(u32::MAX as u128) as u32;
        if let (Some(interval), Some(last)) = (self.tracking_interval, self.last_infer)
            && frame.timestamp.saturating_duration_since(last) < interval
        {
            self.trace.line(format_args!(
                "{} seq={} solved=0 age_us={} total_us={} raw={:?} neutral={:?} filtered={:?} final={:?}",
                now_ms(),
                frame.sequence,
                age_us,
                started.elapsed().as_micros(),
                self.last_raw,
                self.last_neutral,
                self.last_filtered,
                self.last.values()
            ));
            return SolvedFrame {
                landmarks: self.last_landmarks.clone(),
                frame: self.last,
                solve_us: 0,
                solved: false,
                raw: self.last_raw,
                filtered: self.last_filtered,
                eye_ratio: self.last_eye_ratio,
                gate_stats: self.gate.stats(),
            };
        }
        let previous_infer = self.last_infer;
        self.last_infer = Some(frame.timestamp);
        let (landmarks, stages, detect_score, mesh_score, face_area) = if self.no_infer {
            (None, [0.0; 2], 0.0, 0.0, 0.0)
        } else {
            let mut landmarker = self.landmarker.lock().unwrap();
            let landmarks = landmarker.run(&frame.rgba, frame.width, frame.height);
            (
                landmarks,
                landmarker.stage_ms,
                landmarker.detect_score,
                landmarker.mesh_score,
                landmarker.face_area,
            )
        };
        let solve_started = Instant::now();
        let solved = landmarks.as_ref().and_then(|points| {
            self.solver
                .solve_detailed(points, frame.width, frame.height)
        });
        let (raw, eye_ratio, solved_frame) = solved
            .map_or(([0.0; 12], 0.0, TrackingFrame::default()), |value| {
                (value.raw, value.eye_ratio, value.frame)
            });
        let angles = [
            solved_frame.face_angle_x,
            solved_frame.face_angle_y,
            solved_frame.face_angle_z,
        ];
        let values = solved_frame.values();
        let presence = detect_score.min(mesh_score);
        let decision = self.gate.evaluate(
            self.gate_config,
            frame.timestamp,
            presence,
            face_area,
            eye_ratio,
            angles,
            values,
        );
        let dt = previous_infer
            .and_then(|before| frame.timestamp.checked_duration_since(before))
            .unwrap_or_default();
        let dt = if dt.is_zero() {
            1.0 / 30.0
        } else {
            dt.as_secs_f32()
        };
        let tracking = match decision {
            GateDecision::Accept => {
                let filtered = self
                    .filter
                    .apply(values, dt, self.gate.epoch, self.filter_config);
                self.last_raw = raw;
                self.last_filtered = filtered;
                self.last_eye_ratio = eye_ratio;
                TrackingFrame::from_channels_with_valid(filtered, solved_frame.valid)
            }
            GateDecision::Hold => self.last,
            GateDecision::Reject => {
                self.landmarker.lock().unwrap().reset();
                self.filter = ChannelFilters::new();
                self.last_raw = [0.0; 12];
                self.last_filtered = [0.0; 12];
                self.last_eye_ratio = 0.0;
                self.last_landmarks = None;
                crate::model::TrackingFrame::default()
            }
        };
        if decision != GateDecision::Hold {
            self.last = tracking;
        }
        if decision == GateDecision::Accept {
            self.last_neutral = solved_frame.values();
        }
        let solve_us = solve_started.elapsed().as_micros().min(u32::MAX as u128) as u32;
        let solve_ms = solve_us as f32 / 1000.0;
        if self.solver.is_calibrated() {
            CALIBRATION_LOGGED.call_once(|| crate::diag!("tracking: neutral face captured"));
        }
        if tracking.active {
            FIRST_FRAME_LOGGED.call_once(|| {
                crate::diag!("tracking: first frame channels={:?}", tracking.values())
            });
        }
        self.timers.record([
            0.0,
            0.0,
            stages[0],
            stages[1],
            solve_ms,
            started.elapsed().as_secs_f32() * 1000.0,
        ]);
        self.trace.line(format_args!(
            "{} seq={} solved=1 age_us={} detect_ms={:.3} mesh_ms={:.3} solve_us={} total_us={} raw={:?} neutral={:?} filtered={:?} final={:?}",
            now_ms(),
            frame.sequence,
            age_us,
            stages[0],
            stages[1],
            solve_us,
            started.elapsed().as_micros(),
            raw,
            solved_frame.values(),
            self.last_filtered,
            tracking.values()
        ));
        let preview = landmarks.map(|points| {
            points
                .iter()
                .map(|point| [point[0], point[1]])
                .collect::<Vec<_>>()
        });
        if self.landmarks_trace.enabled()
            && let Some(points) = &preview
        {
            let mut line = format!("{} seq={}", now_ms(), frame.sequence);
            for index in [33, 133, 159, 145, 263, 362, 386, 374, 1, 152] {
                let point = points.get(index).copied().unwrap_or([-1.0, -1.0]);
                line.push_str(&format!(" {index}={:.4},{:.4}", point[0], point[1]));
            }
            self.landmarks_trace.line(format_args!("{line}"));
        }
        self.last_landmarks = preview.clone();
        SolvedFrame {
            landmarks: preview,
            frame: tracking,
            solve_us,
            solved: true,
            raw,
            filtered: self.last_filtered,
            eye_ratio: self.last_eye_ratio,
            gate_stats: self.gate.stats(),
        }
    }

    fn provider(&self) -> &str {
        &self.label
    }
}

/// The model the next setup or reload builds. The UI swaps it while tracking
/// runs, so `camera_service` reads it on every setup instead of capturing one.
pub(crate) type ModelSlot = Arc<Mutex<Option<LandmarkerChoice>>>;

pub(crate) fn camera_service(
    model: ModelSlot,
    runtime: runtime::RuntimeChoice,
    no_infer: bool,
    profile: bool,
    settings: crate::settings::Settings,
    notify: impl Fn(service::Signal) + Send + Sync + 'static,
) -> service::CameraService {
    let gate_config = GateConfig {
        acquire: settings.tracking.face_presence_acquire,
        lose: settings.tracking.face_presence_lose,
        grace: std::time::Duration::from_millis(settings.tracking.lose_grace_ms),
        min_area: settings.tracking.min_face_area,
        max_area: settings.tracking.max_face_area,
        min_eye_ratio: settings.tracking.min_eye_face_ratio,
        max_eye_ratio: settings.tracking.max_eye_face_ratio,
        max_head_deg_per_s: settings.tracking.max_head_deg_per_s,
        max_channel_jump: settings.tracking.max_channel_jump,
        ride_over: Duration::from_millis(settings.tracking.dropout_hold_ms),
    };
    let detect_threshold = settings.tracking.min_detection_confidence;
    let filter_config = FilterConfig::from_settings(&settings.tracking.filter);
    let roi_smoothing = settings.tracking.roi_smoothing;
    let roi_move_threshold = settings.tracking.roi_move_threshold;
    let tracking_interval = (settings.performance.tracking_fps > 0)
        .then(|| Duration::from_nanos(1_000_000_000 / settings.performance.tracking_fps as u64));
    let debug = settings.debug;
    let fake_camera = debug
        .then(|| std::env::var_os("ARGON_FAKE_CAMERA"))
        .flatten();
    service::CameraService::spawn(
        move || match fake_camera {
            Some(path) => {
                let path = std::path::PathBuf::from(path);
                let sequence = std::env::var_os("ARGON_FOOTAGE_SEQUENCE").map(|value| {
                    value
                        .to_string_lossy()
                        .split(';')
                        .map(std::path::PathBuf::from)
                        .collect::<Vec<_>>()
                });
                let footage = match sequence {
                    Some(paths) if paths.len() > 1 => source::FootageCamera::from_sequence(&paths),
                    _ => source::FootageCamera::from_image(&path),
                };
                match footage {
                    Ok(camera) => {
                        crate::diag!("camera: using footage {}", path.display());
                        source::AnyCamera::Footage(camera)
                    }
                    Err(error) => {
                        crate::diag!("camera: fake camera failed: {error}; using real camera");
                        source::AnyCamera::Real(source::RealCamera::default())
                    }
                }
            }
            None => source::AnyCamera::Real(source::RealCamera::default()),
        },
        move || {
            let model = model.lock().unwrap().clone();
            let Some(model) = &model else {
                return Err("no valid landmarker selection".into());
            };
            crate::diag!(
                "camera: landmarker id={} detect={} mesh={}",
                model.id,
                model.files.detect_path.display(),
                model.files.mesh_path.display()
            );
            let (plan, warnings) = runtime.resolve();
            for warning in warnings {
                crate::diag!("config: {warning}");
            }
            let env = environment()?;
            let runtime_gpus = runtime.gpus().to_vec();
            let detect = model.files.detect_path.to_string_lossy();
            let mesh = model.files.mesh_path.to_string_lossy();
            let (landmarker, label) =
                ep::create_landmarker(env, &detect, &mesh, &plan, &runtime_gpus)
                    .map_err(|error| error.to_string())?;
            {
                let mut landmarker = landmarker.lock().unwrap();
                landmarker.set_confidence(detect_threshold);
                landmarker.set_roi_smoothing(roi_smoothing, roi_move_threshold);
            }
            Ok(Box::new(SessionInference {
                landmarker,
                label,
                no_infer,
                solver: FaceSolver::new(),
                timers: StageTimers::new(profile),
                gate: TrackingGate::new(),
                gate_config,
                filter: ChannelFilters::new(),
                filter_config,
                last_infer: None,
                tracking_interval,
                trace: Trace::from_env(debug, "ARGON_SOLVE_TRACE"),
                landmarks_trace: Trace::from_env(debug, "ARGON_LANDMARK_TRACE"),
                last_raw: [0.0; 12],
                last_neutral: [0.0; 12],
                last_filtered: [0.0; 12],
                last_eye_ratio: 0.0,
                last_landmarks: None,
                last: crate::model::TrackingFrame::default(),
            }))
        },
        notify,
    )
}

/// `--test-ep`: the full provider trial with the selected models, headlessly.
/// Proves the packaged layout is alive: ONNX Runtime loads, the archives'
/// assets resolve, and one provider verifies (CPU alone verifies fine, no
/// GPU is required). Release smoke tests call this.
pub fn test_ep(model: Option<LandmarkerChoice>) -> Result<String, Box<dyn Error>> {
    let Some(model) = model else {
        return Err("no valid landmarker selection".into());
    };
    crate::diag!(
        "test-ep: landmarker id={} detect={} mesh={}",
        model.id,
        model.files.detect_path.display(),
        model.files.mesh_path.display()
    );
    let env = environment()?;
    let gpus = crate::gpu::detect();
    let detect = model.files.detect_path.to_string_lossy();
    let mesh = model.files.mesh_path.to_string_lossy();
    let (_landmarker, label) = ep::create_landmarker(
        env,
        &detect,
        &mesh,
        &crate::config::LandmarkerPlan::Auto,
        &gpus,
    )?;
    Ok(label)
}
