use super::store::LastCamera;

/// Whether and how to start the camera at launch, decided once from the
/// configured flags, the saved settings, and the discovered device list.
/// A restore is driven by `match_saved`, not a raw index probe.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StartupDecision {
    /// No saved device; start the configured camera index.
    Configured(u32),
    /// A saved camera matched; start its current index.
    Restore(u32),
    /// The saved camera is gone or ambiguous; show a picker, start nothing.
    Missing,
    /// Nothing requested; start nothing.
    Off,
}

pub(crate) fn startup_decision(
    no_camera: bool,
    requested_index: u32,
    saved: &LastCamera,
    camera_on: bool,
    devices: &[crate::ort::source::DeviceInfo],
) -> StartupDecision {
    if no_camera || !camera_on {
        return StartupDecision::Off;
    }
    // A name-only saved camera is still a valid identity for match_saved. The
    // saved device wins over the configured index, which can shift between launches.
    if saved.name.is_none() && saved.index.is_none() {
        return StartupDecision::Configured(requested_index);
    }
    match crate::ort::matching::match_saved(saved, devices) {
        crate::ort::matching::CameraMatch::Match(index) => StartupDecision::Restore(index),
        _ => StartupDecision::Missing,
    }
}
