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
