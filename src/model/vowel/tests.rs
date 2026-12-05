use super::*;
use ayagami::file::ParsedModel;
use ayagami_render::ParamInfo;

fn host(open_max: f32, form_max: f32) -> ParamHost {
    let params = [
        ("ParamMouthOpenY", 0.0, open_max, 0.0),
        ("ParamMouthForm", -1.0, form_max, 0.0),
    ]
    .into_iter()
    .enumerate()
    .map(|(uid, (id, min, max, default))| ParamInfo::<ParsedModel> {
        uid: uid as u32,
        id: id.into(),
        min,
        max,
        default,
    })
    .collect();
    ParamHost::new(params)
}

#[test]
fn table_covers_all_five_vowels() {
    let expected = [
        (Vowel::A, (0.85, 0.0)),
        (Vowel::I, (0.25, 0.8)),
        (Vowel::U, (0.2, -0.8)),
        (Vowel::E, (0.5, 0.4)),
        (Vowel::O, (0.6, -0.6)),
    ];
    assert_eq!(Vowel::ALL.len(), expected.len());
    for (vowel, shape) in expected {
        assert_eq!(vowel.shape(), shape);
        assert_eq!(Vowel::parse(vowel.key()), Some(vowel));
    }
    assert_eq!(Vowel::parse("off"), None);
    assert_eq!(Vowel::parse(""), None);
    assert_eq!(Vowel::parse("bogus"), None);
}

#[test]
fn invalid_latch_parses_to_off() {
    let mut host = host(1.0, 1.0);
    host.set_scratch(0, 0.4);
    let mut state = MouthShapeState::new(Some(0), None);
    state.parse("bogus");
    state.apply(&mut host, 1.0);
    assert_eq!(host.get(0), 0.4);
}

#[test]
fn zero_blend_returns_the_tracked_value_exactly() {
    let mut host = host(1.0, 1.0);
    host.set_scratch(0, 0.33);
    host.set_scratch(1, -0.21);
    let mut state = MouthShapeState::new(Some(0), Some(1));
    state.set(Some(Vowel::A));
    state.apply(&mut host, 0.0);
    assert_eq!(host.get(0), 0.33);
    assert_eq!(host.get(1), -0.21);
}

#[test]
fn blend_reaches_the_target_after_120_ms() {
    let mut host = host(1.0, 1.0);
    host.set_scratch(0, 0.33);
    let mut state = MouthShapeState::new(Some(0), None);
    state.set(Some(Vowel::A));

    state.apply(&mut host, 0.060);
    let halfway = host.get(0);
    assert!((halfway - 0.425).abs() < 1e-6);

    state.apply(&mut host, 0.060);
    assert!((host.get(0) - 0.85).abs() < 1e-6);
}

#[test]
fn open_never_closes_below_the_tracked_value() {
    let mut above = host(1.0, 1.0);
    above.set_scratch(0, 0.9);
    let mut state = MouthShapeState::new(Some(0), None);
    state.set(Some(Vowel::A));
    state.apply(&mut above, 1.0);
    assert_eq!(above.get(0), 0.9);

    let mut host = host(1.0, 1.0);
    host.set_scratch(0, 0.30);
    let mut state = MouthShapeState::new(Some(0), None);
    state.set(Some(Vowel::A));
    state.apply(&mut host, 0.060);
    assert!((host.get(0) - 0.425).abs() < 1e-6);
}

#[test]
fn target_is_clamped_to_the_parameter_range() {
    let mut host = host(0.5, 1.0);
    let mut state = MouthShapeState::new(Some(0), None);
    state.set(Some(Vowel::A));
    state.apply(&mut host, 1.0);
    assert_eq!(host.get(0), 0.5);
}

#[test]
fn availability_needs_at_least_one_mouth_parameter() {
    assert!(!MouthShapeState::new(None, None).available());
    assert!(MouthShapeState::new(Some(0), None).available());
    assert!(MouthShapeState::new(None, Some(1)).available());
}

#[test]
fn cleared_latch_leaves_the_tracked_mouth_alone() {
    let mut host = host(1.0, 1.0);
    host.set_scratch(0, 0.4);
    let mut state = MouthShapeState::new(Some(0), None);
    state.set(Some(Vowel::A));
    state.apply(&mut host, 1.0);
    state.set(None);
    host.set_scratch(0, 0.4);
    state.apply(&mut host, 1.0);
    assert_eq!(host.get(0), 0.4);
}
