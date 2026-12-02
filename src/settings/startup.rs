use super::store::LastCamera;

/// Whether and how to start the camera at launch, decided once from the
/// configured flags, the saved settings, and the discovered device list.
/// A restore is driven by `match_saved`, not a raw index probe.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StartupDecision {
    /// A configured request wins; start the given camera index.
    Configured(u32),
    /// No override; restore the saved camera if it is still present.
    Restore(u32),
    /// The saved camera is gone or ambiguous; show a picker, start nothing.
    Missing,
    /// Nothing requested; start nothing.
    Off,
}

pub(crate) fn startup_decision(
    configured_requested: bool,
    no_camera: bool,
    requested_index: u32,
    saved: &LastCamera,
    camera_on: bool,
    devices: &[crate::ort::source::DeviceInfo],
) -> StartupDecision {
    if configured_requested {
        if no_camera {
            return StartupDecision::Off;
        }
        return StartupDecision::Configured(requested_index);
    }
    // A name-only saved camera is still a valid identity for match_saved, so
    // only camera_on / no_camera / "nothing saved at all" gate the restore.
    if no_camera || !camera_on || (saved.name.is_none() && saved.index.is_none()) {
        return StartupDecision::Off;
    }
    match crate::ort::matching::match_saved(saved, devices) {
        crate::ort::matching::CameraMatch::Match(index) => StartupDecision::Restore(index),
        _ => StartupDecision::Missing,
    }
}
