//! The ONNX runtime choice: one shared setting the camera service reads on every
//! Start, so a change applies on the next Start and never hot-swaps a live
//! session. Selection reuses the single `config` parse/resolve path; the actual
//! provider comes from `ep`'s verification, never from the user's input.

use std::sync::{Arc, Mutex};

use crate::config::{self, LandmarkerPlan};
use crate::gpu::{self, EpKind, GpuInfo};

/// One selectable runtime. `value` is the persisted setting string; `label` is
/// what the dropdown shows. Options are built from the real GPU inventory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeOption {
    pub value: String,
    pub label: String,
}

/// Shared runtime choice. Clone it into the camera setup closure and the window
/// manager; both read/write the same string. `gpu.landmarker`, when set,
/// overrides the stored choice and locks it.
#[derive(Clone)]
pub struct RuntimeChoice {
    raw: Arc<Mutex<String>>,
    gpus: Arc<Vec<GpuInfo>>,
    setting_override: Option<String>,
}

impl RuntimeChoice {
    pub fn new(initial: String, gpus: Vec<GpuInfo>, setting_override: Option<String>) -> Self {
        Self {
            raw: Arc::new(Mutex::new(initial)),
            gpus: Arc::new(gpus),
            setting_override,
        }
    }

    /// The effective setting string: the configured override when present, else
    /// the stored choice. Missing/invalid/unavailable values demote to Auto
    /// inside `resolve`, matching the existing selection rules.
    pub fn current_value(&self) -> String {
        self.setting_override
            .clone()
            .unwrap_or_else(|| self.raw.lock().unwrap().clone())
    }

    pub fn setting_override(&self) -> Option<&str> {
        self.setting_override.as_deref()
    }

    /// The real GPU inventory, used by `create_landmarker` to pin and label EPs.
    pub fn gpus(&self) -> &[GpuInfo] {
        &self.gpus
    }

    /// Dropdown options from the real hardware inventory: Auto, CPU, then each
    /// GPU provider candidate. CoreML has no setting spelling in the existing
    /// parser, so it is not offered here (Auto still selects it on macOS).
    pub fn options(&self) -> Vec<RuntimeOption> {
        let mut out = vec![
            RuntimeOption {
                value: "auto".into(),
                label: "Auto".into(),
            },
            RuntimeOption {
                value: "cpu".into(),
                label: "CPU".into(),
            },
        ];
        let mut physical = std::collections::HashSet::new();
        for candidate in gpu::rank_candidates(&self.gpus) {
            let (value, ep_label) = match candidate.ep {
                EpKind::Cuda => (
                    format!("cuda:{}", candidate.device_id),
                    EpKind::Cuda.label(),
                ),
                EpKind::DirectMl => (
                    format!("directml:{}", candidate.gpu.unwrap_or(0)),
                    EpKind::DirectMl.label(),
                ),
                EpKind::Cpu | EpKind::CoreMl => continue,
            };
            if out.iter().any(|option| option.value == value) {
                continue;
            }
            let gpu = candidate
                .gpu
                .and_then(|index| self.gpus.iter().find(|gpu| gpu.index == index));
            // Two inventory entries for one physical card get one dropdown row.
            if !physical.insert((
                ep_label,
                gpu.map(|gpu| (gpu.vendor_id, gpu.device_id, gpu.name.as_str())),
            )) {
                continue;
            }
            let name = gpu.map(|gpu| gpu.name.as_str()).unwrap_or(ep_label);
            out.push(RuntimeOption {
                value,
                label: format!("{ep_label} · {name}"),
            });
        }
        out
    }

    /// Why the stored choice cannot be honoured, as one plain sentence for the UI.
    pub fn fallback_reason(&self) -> String {
        self.resolve().1.join(" ")
    }

    /// The stored choice's index in the option list, if it is still offered.
    pub fn selected_position(&self) -> Option<usize> {
        let value = self.current_value();
        self.options()
            .iter()
            .position(|option| option.value == value)
    }

    /// Change the stored choice. Rejected only under a configured override or
    /// for an unknown option; the window manager reopens tracking after a
    /// change so it applies without asking the user to stop anything.
    pub fn select(&self, value: &str) -> Result<(), String> {
        if let Some(value) = &self.setting_override {
            return Err(format!(
                "gpu.landmarker={value} overrides the runtime choice"
            ));
        }
        if !self.options().iter().any(|option| option.value == value) {
            return Err(format!("\"{value}\" is not an available runtime"));
        }
        *self.raw.lock().unwrap() = value.to_string();
        Ok(())
    }

    /// Resolve the effective choice into a plan through the single existing
    /// selection path. Called by the camera setup closure on every Start.
    pub fn resolve(&self) -> (LandmarkerPlan, Vec<String>) {
        let raw = self.current_value();
        let mut warnings = Vec::new();
        let target = config::parse_landmarker(
            &|key| (key == "gpu.landmarker").then(|| raw.clone()),
            &mut warnings,
        );
        let (plan, resolve_warnings) = config::resolve_landmarker(&target, &self.gpus);
        warnings.extend(resolve_warnings);
        (plan, warnings)
    }
}

/// The EP category a verified provider label actually ran on. Labels come from
/// `ep::candidate_label`, which starts with the EP name.
fn actual_ep(provider: &str) -> EpKind {
    if provider.starts_with(EpKind::Cuda.label()) {
        EpKind::Cuda
    } else if provider.starts_with(EpKind::DirectMl.label()) {
        EpKind::DirectMl
    } else if provider.starts_with(EpKind::CoreMl.label()) {
        EpKind::CoreMl
    } else {
        EpKind::Cpu
    }
}

/// The EP category a setting string requests, or None for Auto/name requests.
fn requested_ep(value: &str) -> Option<EpKind> {
    let mut warnings = Vec::new();
    let target = config::parse_landmarker(
        &|key| (key == "gpu.landmarker").then(|| value.to_string()),
        &mut warnings,
    );
    match target {
        config::LandmarkerTarget::Cpu => Some(EpKind::Cpu),
        config::LandmarkerTarget::Cuda(_) => Some(EpKind::Cuda),
        config::LandmarkerTarget::DirectMl(_) => Some(EpKind::DirectMl),
        config::LandmarkerTarget::Auto | config::LandmarkerTarget::Name(_) => None,
    }
}

/// Format what is actually running from the verified provider label, not the
/// user's input. Returns (display label, fell back). Auto reports the engaged
/// EP in parentheses; a pinned request that fell back names the real EP and
/// marks the fallback.
pub fn resolved_label(choice: &str, actual_provider: &str) -> (String, bool) {
    let actual = actual_ep(actual_provider);
    let requested = requested_ep(choice);
    let choice_label = match requested {
        None => "Auto",
        Some(EpKind::Cpu) => "CPU",
        Some(EpKind::Cuda) => "CUDA",
        Some(EpKind::DirectMl) => "DirectML",
        Some(EpKind::CoreMl) => "CoreML",
    };
    match requested {
        None => (format!("{choice_label} ({})", actual.label()), false),
        Some(requested) if requested == actual => (choice_label.to_string(), false),
        Some(requested) => (
            format!("{choice_label} → {} (fallback)", actual.label()),
            requested != actual,
        ),
    }
}

#[cfg(test)]
mod tests;
