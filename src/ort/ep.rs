//! Execution-provider selection built on hardware facts, never on registration
//! success: every candidate is proven to have actually run the graph (ONNX
//! Runtime happily registers CUDA with no NVIDIA GPU and executes on CPU).

use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ort::ep::ExecutionProviderDispatch;
use ort::session::Session;

use super::landmarker::Landmarker;
use crate::config::LandmarkerPlan;
use crate::diag;
use crate::gpu::{self, Candidate, EpKind, GpuInfo};

/// The landmarker handle shared between the inference thread and frame callers.
pub type SharedLandmarker = Arc<Mutex<Landmarker>>;

/// Builds one final (unprofiled) session for the landmarker.
pub fn build_session(
    env: &ort::environment::Environment,
    path: &str,
    eps: impl IntoIterator<Item = ExecutionProviderDispatch>,
) -> Result<Session, Box<dyn Error>> {
    let eps: Vec<ExecutionProviderDispatch> = eps.into_iter().collect();
    let mut builder = Session::builder(env)?
        .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level1)?;
    if !eps.is_empty() {
        builder = builder.with_execution_providers(eps)?;
    }
    Ok(builder.commit_from_file(path)?)
}

/// The name ONNX Runtime puts on each node in the execution profile.
fn provider_name(kind: EpKind) -> Option<&'static str> {
    match kind {
        EpKind::Cuda => Some("CUDAExecutionProvider"),
        EpKind::DirectMl => Some("DmlExecutionProvider"),
        EpKind::CoreMl => Some("CoreMLExecutionProvider"),
        EpKind::Cpu => None,
    }
}

/// The EP dispatch list for a candidate. `error_on_failure` means an EP that
/// cannot register is a hard error, not a silent CPU fallback. Availability
/// mirrors the per-OS ort features in Cargo.toml; if that ever changes, the
/// profile/latency verification rejects the accidental CPU session anyway.
fn dispatches(candidate: &Candidate) -> Vec<ExecutionProviderDispatch> {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    if candidate.ep == EpKind::Cuda {
        return vec![
            ort::ep::CUDA::default()
                .with_device_id(candidate.device_id)
                .build()
                .error_on_failure(),
        ];
    }
    #[cfg(target_os = "windows")]
    if candidate.ep == EpKind::DirectMl {
        return vec![
            ort::ep::DirectML::default()
                .with_device_id(candidate.device_id)
                .build()
                .error_on_failure(),
        ];
    }
    #[cfg(target_os = "macos")]
    if candidate.ep == EpKind::CoreMl {
        return vec![ort::ep::CoreML::default().build().error_on_failure()];
    }
    // Unsupported providers fall back to CPU here and must still pass verification.
    Vec::new()
}

fn candidate_label(candidate: &Candidate, gpus: &[GpuInfo]) -> String {
    match candidate
        .gpu
        .and_then(|i| gpus.iter().find(|g| g.index == i))
    {
        Some(gpu) => format!(
            "{} on gpu {} ({})",
            candidate.ep.label(),
            gpu.index,
            gpu.name
        ),
        None => candidate.ep.label().to_string(),
    }
}

/// One warm-up run of the model's real input shape (zeros, outputs discarded).
fn warmup(session: &mut Session) -> Result<f32, Box<dyn Error>> {
    let input = session
        .inputs()
        .first()
        .ok_or_else(|| std::io::Error::other("session has no inputs"))?
        .dtype()
        .clone();
    let ort::value::ValueType::Tensor { ty, shape, .. } = &input else {
        return Err(std::io::Error::other("session input is not a tensor").into());
    };
    if *ty != ort::value::TensorElementType::Float32 {
        return Err(std::io::Error::other("session input is not f32").into());
    }
    let dims: Vec<usize> = shape.iter().copied().map(|d| d.max(1) as usize).collect();
    let len: usize = dims.iter().product();
    let tensor = ort::value::Tensor::from_array((dims, vec![0.0_f32; len].into_boxed_slice()))?;
    let started = std::time::Instant::now();
    session.run(ort::inputs![tensor])?;
    Ok(started.elapsed().as_secs_f32() * 1000.0)
}

/// Best-of-N warm-up time, in ms; repeated runs because the first one pays for
/// EP kernel initialization.
fn best_of(session: &mut Session, runs: u32) -> Result<f32, Box<dyn Error>> {
    let mut best = f32::MAX;
    for _ in 0..runs {
        best = best.min(warmup(session)?);
    }
    Ok(best)
}

/// Node -> provider counts from one ORT chrome-trace profile JSON.
fn profile_counts(path: &Path) -> Result<BTreeMap<String, usize>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("unreadable profile: {e}"))?;
    // Remove the profile before parsing so malformed JSON does not leave it behind.
    let _ = std::fs::remove_file(path);
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("bad profile JSON: {e}"))?;
    let events = match json.get("traceEvents") {
        Some(serde_json::Value::Array(events)) => events,
        Some(_) => return Err("profile traceEvents is not an array".to_string()),
        None => json.as_array().ok_or("no trace events in profile")?,
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for event in events {
        if let Some(provider) = event
            .pointer("/args/provider")
            .and_then(serde_json::Value::as_str)
        {
            *counts.entry(provider.to_string()).or_default() += 1;
        }
    }
    Ok(counts)
}

/// A FILE-name prefix inside the existing temp dir (ORT appends a timestamp +
/// .json); as a directory component it would point at a path that doesn't exist.
fn profile_prefix(candidate: &Candidate, model: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "argon-ep-{}-{}-{model}",
        std::process::id(),
        candidate.device_id.max(0)
    ))
}

fn err_str(error: Box<dyn Error>) -> String {
    error.to_string()
}

/// Builds + warms up + PROVES one candidate. Ok(note) = how it was proven.
fn try_candidate(
    env: &ort::environment::Environment,
    detect_path: &str,
    mesh_path: &str,
    candidate: &Candidate,
) -> Result<String, String> {
    if candidate.ep == EpKind::Cpu {
        let mut detect = build_session(env, detect_path, Vec::new()).map_err(err_str)?;
        let mut mesh = build_session(env, mesh_path, Vec::new()).map_err(err_str)?;
        warmup(&mut detect).map_err(err_str)?;
        warmup(&mut mesh).map_err(err_str)?;
        return Ok(
            "cpu baseline (reason: requested or no GPU candidate proved itself)".to_string(),
        );
    }
    let expected = provider_name(candidate.ep).unwrap_or_default().to_string();
    let eps = dispatches(candidate);

    let mut detect = match build_session_profiled(env, detect_path, &eps, candidate, "detect") {
        Ok(session) => session,
        Err(error) => {
            return Err(format!(
                "provider not engaged: detector session failed: {error}"
            ));
        }
    };
    if let Err(error) = warmup(&mut detect) {
        return Err(format!(
            "provider not engaged: detector warm-up failed: {}",
            err_str(error)
        ));
    }
    let mut mesh = match build_session_profiled(env, mesh_path, &eps, candidate, "mesh") {
        Ok(session) => session,
        Err(error) => {
            return Err(format!(
                "provider not engaged: mesh session failed: {error}"
            ));
        }
    };
    if let Err(error) = warmup(&mut mesh) {
        return Err(format!(
            "provider not engaged: mesh warm-up failed: {}",
            err_str(error)
        ));
    }

    let mut seen = 0usize;
    let mut on_expected = 0usize;
    let mut on_cpu = 0usize;
    let mut profiling_worked = true;
    for (model, finalized) in [
        ("detector", detect.end_profiling()),
        ("mesh", mesh.end_profiling()),
    ] {
        let counts = match finalized {
            Ok(name) => match profile_counts(Path::new(&name)) {
                Ok(counts) => counts,
                Err(error) => {
                    diag!(
                        "{} profile unusable: {error}",
                        crate::logging::tag::WARN_TRACK
                    );
                    profiling_worked = false;
                    continue;
                }
            },
            Err(error) => {
                diag!(
                    "{} session profiling unavailable: {error}",
                    crate::logging::tag::WARN_TRACK
                );
                profiling_worked = false;
                continue;
            }
        };
        let mut session_seen = 0usize;
        for (provider, count) in &counts {
            session_seen += count;
            seen += count;
            if provider == &expected {
                on_expected += count;
            } else if provider == "CPUExecutionProvider" {
                on_cpu += count;
            }
        }
        // One line per model so a CPU fallback cannot hide behind the other.
        diag!(
            "{} {model} session: {session_seen} nodes {counts:?}",
            crate::logging::tag::DEBUG_TRACK
        );
    }
    if profiling_worked && seen > 0 {
        if on_expected == 0 {
            return Err(format!(
                "provider not engaged: all {seen} executed nodes ran on other providers ({on_cpu} on CPU), none on {expected}"
            ));
        }
        return Ok(format!(
            "verified by profile: {on_expected} nodes on {expected}, {on_cpu} on CPU"
        ));
    }

    // Without profiling, require a speedup over CPU to reject silent CPU fallback.
    let candidate_ms =
        best_of(&mut detect, 3).map_err(err_str)? + best_of(&mut mesh, 3).map_err(err_str)?;
    let mut cpu_detect = build_session(env, detect_path, Vec::new()).map_err(err_str)?;
    let mut cpu_mesh = build_session(env, mesh_path, Vec::new()).map_err(err_str)?;
    warmup(&mut cpu_detect).map_err(err_str)?;
    warmup(&mut cpu_mesh).map_err(err_str)?;
    let cpu_ms = best_of(&mut cpu_detect, 3).map_err(err_str)?
        + best_of(&mut cpu_mesh, 3).map_err(err_str)?;
    // shortcut: 1.2x latency margin; revisit if GPU launch overhead rejects tiny models.
    if candidate_ms * 1.2 < cpu_ms {
        Ok(format!(
            "verified by latency: {candidate_ms:.1} ms vs {cpu_ms:.1} ms on CPU"
        ))
    } else {
        Err(format!(
            "engaged but slower than CPU: {candidate_ms:.1} ms vs {cpu_ms:.1} ms; counting as not engaged"
        ))
    }
}

fn build_session_profiled(
    env: &ort::environment::Environment,
    path: &str,
    eps: &[ExecutionProviderDispatch],
    candidate: &Candidate,
    model: &str,
) -> Result<Session, Box<dyn Error>> {
    Ok(Session::builder(env)?
        .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level1)?
        .with_execution_providers(eps)?
        .with_profiling(profile_prefix(candidate, model))?
        .commit_from_file(path)?)
}

/// `cuda:<i>` addresses the i-th NVIDIA GPU, not a DXGI index.
fn pinned_candidate(gpus: &[GpuInfo], ep: EpKind, gpu_index: usize) -> Candidate {
    let device_id = if ep == EpKind::Cuda {
        gpus.iter()
            .find(|g| g.index == gpu_index)
            .and_then(|g| g.nvidia_ordinal)
            .unwrap_or(0) as i32
    } else {
        gpu_index as i32
    };
    Candidate {
        ep,
        gpu: Some(gpu_index),
        device_id,
    }
}

/// Tries candidates in order until one is PROVEN to run both models. A pinned
/// request that cannot be verified is warned about, then automatic detection
/// runs in full. Never trusts registration; never trusts user input.
pub fn create_landmarker(
    env: &ort::environment::Environment,
    detect_path: &str,
    mesh_path: &str,
    plan: &LandmarkerPlan,
    gpus: &[GpuInfo],
) -> Result<(SharedLandmarker, String), Box<dyn Error>> {
    let mut queue: Vec<Candidate> = match plan {
        LandmarkerPlan::Auto => gpu::rank_candidates(gpus),
        LandmarkerPlan::Cpu => vec![Candidate {
            ep: EpKind::Cpu,
            gpu: None,
            device_id: 0,
        }],
        LandmarkerPlan::Gpu { ep, gpu } => {
            vec![pinned_candidate(gpus, *ep, *gpu)]
        }
    };
    let pinned_failed = plan != &LandmarkerPlan::Auto && plan != &LandmarkerPlan::Cpu;
    let mut demoted = false;

    let mut next = 0;
    while next < queue.len() {
        let candidate = queue[next].clone();
        next += 1;
        crate::diag!(
            "{} trying execution provider: {}",
            crate::logging::tag::DEBUG_TRACK,
            candidate_label(&candidate, gpus)
        );
        match try_candidate(env, detect_path, mesh_path, &candidate) {
            Ok(note) => {
                let label = candidate_label(&candidate, gpus);
                // Disable profiling for the long-lived sessions to avoid growing trace files.
                let landmarker =
                    Landmarker::new(env, detect_path, mesh_path, dispatches(&candidate)).map_err(
                        |error| {
                            format!("{label} was verified but its final session failed: {error}")
                        },
                    )?;
                crate::diag!(
                    "{} face landmarker {}  ({note})",
                    crate::logging::tag::TRACK,
                    label
                );
                return Ok((
                    std::sync::Arc::new(std::sync::Mutex::new(landmarker)),
                    label,
                ));
            }
            Err(reason) => {
                crate::diag!(
                    "{} {} rejected: {reason}",
                    crate::logging::tag::WARN_TRACK,
                    candidate_label(&candidate, gpus)
                );
                if pinned_failed && !demoted {
                    demoted = true;
                    crate::diag!(
                        "{} requested landmarker provider rejected: {reason}; using automatic detection instead",
                        crate::logging::tag::WARN_TRACK
                    );
                    queue.extend(
                        gpu::rank_candidates(gpus).into_iter().filter(|c| {
                            !(c.ep == candidate.ep && c.device_id == candidate.device_id)
                        }),
                    );
                }
            }
        }
    }
    Err(std::io::Error::other("no execution provider proved it could run the models").into())
}

#[cfg(test)]
mod tests;
