use crate::gpu::{self, GpuInfo};

use super::types::{LandmarkerPlan, LandmarkerTarget};

/// Resolve a requested landmarker target against the real hardware inventory.
/// Shared by `Config::resolve_landmarker` and the runtime-choice switcher so
/// there is exactly one selection path. Unavailable requests demote to `Auto`.
pub(crate) fn resolve_landmarker(
    target: &LandmarkerTarget,
    gpus: &[GpuInfo],
) -> (LandmarkerPlan, Vec<String>) {
    let mut warnings = Vec::new();
    let ranked = gpu::rank_candidates(gpus);
    let plan = match target {
        LandmarkerTarget::Auto => LandmarkerPlan::Auto,
        LandmarkerTarget::Cpu => LandmarkerPlan::Cpu,
        // CUDA ordinals differ from inventory indexes.
        LandmarkerTarget::Cuda(Some(ordinal)) => match gpu::by_cuda_ordinal(gpus, *ordinal) {
            // Hardware presence is not proof that the provider can run there.
            Ok(found) => LandmarkerPlan::Gpu {
                ep: gpu::EpKind::Cuda,
                gpu: found.index,
            },
            Err(reason) => {
                warn_rejected(&mut warnings, &format!("cuda:{ordinal}"), &reason);
                LandmarkerPlan::Auto
            }
        },
        LandmarkerTarget::Cuda(None) => match ranked.iter().find(|c| c.ep == gpu::EpKind::Cuda) {
            Some(candidate) => LandmarkerPlan::Gpu {
                ep: gpu::EpKind::Cuda,
                gpu: candidate.gpu.unwrap_or(candidate.device_id as usize),
            },
            None => {
                warn_rejected(&mut warnings, "cuda", "no NVIDIA GPU is present");
                LandmarkerPlan::Auto
            }
        },
        LandmarkerTarget::DirectMl(Some(index)) => match gpu::by_index(gpus, *index) {
            Ok(found) => plan_on(
                &ranked,
                gpu::EpKind::DirectMl,
                found.index,
                &format!("directml:{index}"),
                &mut warnings,
            ),
            Err(reason) => {
                warn_rejected(&mut warnings, &format!("directml:{index}"), &reason);
                LandmarkerPlan::Auto
            }
        },
        LandmarkerTarget::DirectMl(None) => {
            match ranked.iter().find(|c| c.ep == gpu::EpKind::DirectMl) {
                Some(candidate) => LandmarkerPlan::Gpu {
                    ep: gpu::EpKind::DirectMl,
                    gpu: candidate.gpu.unwrap_or(0),
                },
                None => {
                    warn_rejected(
                        &mut warnings,
                        "directml",
                        "no GPU here can run DirectML (needs Windows + a hardware adapter)",
                    );
                    LandmarkerPlan::Auto
                }
            }
        }
        LandmarkerTarget::Name(needle) => match gpu::by_name(gpus, needle) {
            Ok(found) => match ranked.iter().find(|c| c.gpu == Some(found.index)) {
                Some(candidate) => LandmarkerPlan::Gpu {
                    ep: candidate.ep,
                    gpu: found.index,
                },
                None => {
                    warn_rejected(
                        &mut warnings,
                        needle,
                        &format!(
                            "gpu {} ({}) has no usable provider",
                            found.index, found.name
                        ),
                    );
                    LandmarkerPlan::Auto
                }
            },
            Err(reason) => {
                warn_rejected(&mut warnings, needle, &reason);
                LandmarkerPlan::Auto
            }
        },
    };
    (plan, warnings)
}

/// Pin `ep` to a specific GPU, but only if this machine can actually run that
/// provider there (the ranked list is the authority). Otherwise: reject, Auto.
fn plan_on(
    ranked: &[gpu::Candidate],
    ep: gpu::EpKind,
    gpu_index: usize,
    asked: &str,
    warnings: &mut Vec<String>,
) -> LandmarkerPlan {
    if ranked
        .iter()
        .any(|c| c.ep == ep && c.gpu == Some(gpu_index))
    {
        LandmarkerPlan::Gpu { ep, gpu: gpu_index }
    } else {
        warn_rejected(
            warnings,
            asked,
            &format!("{ep:?} cannot run on gpu {gpu_index} on this machine"),
        );
        LandmarkerPlan::Auto
    }
}

pub(super) fn warn_rejected(warnings: &mut Vec<String>, asked: &str, reason: &str) {
    warnings.push(format!(
        "setting request \"{asked}\" rejected: {reason}; using automatic detection instead"
    ));
}
