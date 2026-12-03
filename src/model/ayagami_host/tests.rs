use super::*;

fn params() -> Vec<ParamInfo<ParsedModel>> {
    vec![
        ParamInfo {
            uid: 0,
            id: "ParamAngleX".into(),
            min: -30.0,
            max: 30.0,
            default: 0.0,
        },
        ParamInfo {
            uid: 1,
            id: "ParamEyeLOpen".into(),
            min: 0.0,
            max: 1.9,
            default: 1.0,
        },
    ]
}

#[test]
fn registry_resolves_ids_and_metadata() {
    let host = ParamHost::new(params());
    assert_eq!(host.registry().len(), 2);
    let uid = host.registry().uid_of("ParamEyeLOpen").expect("known id");
    let meta = host.registry().get(uid).expect("known uid");
    assert_eq!(meta.id, "ParamEyeLOpen");
    assert_eq!(meta.min, 0.0);
    assert_eq!(meta.max, 1.9);
    assert_eq!(meta.default, 1.0);
    assert_eq!(host.registry().uid_of("ParamMissing"), None);
    assert_eq!(host.registry().get(99), None);
}

#[test]
fn base_is_persistent_and_scratch_is_frame_local() {
    let mut host = ParamHost::new(params());
    let angle = host.registry().uid_of("ParamAngleX").unwrap();
    host.set_base(angle, 12.0);
    assert_eq!(host.base(angle), 12.0);
    assert_eq!(host.get(angle), 12.0);

    host.set_scratch(angle, -5.0);
    assert_eq!(host.get(angle), -5.0);
    assert_eq!(host.base(angle), 12.0);

    host.begin_frame();
    assert_eq!(host.get(angle), 12.0);
    assert_eq!(host.base(angle), 12.0);
}

#[test]
fn scratch_effects_do_not_accumulate() {
    let mut host = ParamHost::new(params());
    let eye = host.registry().uid_of("ParamEyeLOpen").unwrap();
    host.set_scratch(eye, host.get(eye) * 0.5);
    assert_eq!(host.get(eye), 0.5);
    host.begin_frame();
    host.set_scratch(eye, host.get(eye) * 0.5);
    assert_eq!(
        host.get(eye),
        0.5,
        "blink multiplies the base, not last frame"
    );
}
