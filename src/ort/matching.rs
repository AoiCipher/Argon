use super::source::DeviceInfo;
use crate::settings::LastCamera;

#[allow(dead_code)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CameraMatch {
    Match(u32),
    Ambiguous,
    NotFound,
}

/// An index-only selection is a hint, not a stable device identity.
#[allow(dead_code)]
pub(crate) fn match_saved(saved: &LastCamera, devices: &[DeviceInfo]) -> CameraMatch {
    let Some(name) = saved.name.as_deref() else {
        return saved
            .index
            .and_then(|index| devices.iter().find(|device| device.index == index))
            .map_or(CameraMatch::NotFound, |device| {
                CameraMatch::Match(device.index)
            });
    };
    let mut matches = devices.iter().filter(|device| device.name == name);
    let Some(first) = matches.next() else {
        return CameraMatch::NotFound;
    };
    if matches.next().is_none() {
        return CameraMatch::Match(first.index);
    }
    saved
        .index
        .and_then(|index| {
            devices
                .iter()
                .find(|device| device.index == index && device.name == name)
        })
        .map_or(CameraMatch::Ambiguous, |device| {
            CameraMatch::Match(device.index)
        })
}

#[cfg(test)]
mod tests;
