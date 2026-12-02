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
mod tests {
    use super::*;
    fn device(index: u32, name: &str) -> DeviceInfo {
        DeviceInfo {
            index,
            name: name.into(),
            description: String::new(),
        }
    }
    #[test]
    fn saved_camera_requires_name_evidence_or_an_explicit_index_only_hint() {
        let devices = vec![device(0, "A"), device(1, "B"), device(2, "B")];
        for (index, name, expected) in [
            (Some(2), Some("A"), CameraMatch::Match(0)),
            (Some(1), Some("B"), CameraMatch::Match(1)),
            (Some(0), Some("B"), CameraMatch::Ambiguous),
            (None, Some("B"), CameraMatch::Ambiguous),
            (Some(0), Some("absent"), CameraMatch::NotFound),
            (Some(2), None, CameraMatch::Match(2)),
            (Some(99), None, CameraMatch::NotFound),
            (None, None, CameraMatch::NotFound),
        ] {
            assert_eq!(
                match_saved(
                    &LastCamera {
                        index,
                        name: name.map(str::to_owned)
                    },
                    &devices
                ),
                expected
            );
        }
    }
}
