use super::*;
use ayagami_render::ParamInfo;

fn hiyori_bundle() -> Option<ModelBundle> {
    crate::model::character_asset("hiyori_vts/hiyori.model3.json")
        .map(|path| ModelBundle::load(&path))
}

fn host() -> ParamHost {
    let params = vec![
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
            default: 1.9,
        },
        ParamInfo {
            uid: 2,
            id: "ParamEyeROpen".into(),
            min: 0.0,
            max: 1.9,
            default: 1.9,
        },
    ];
    ParamHost::new(params)
}

#[test]
fn hiyori_blink_targets_both_eyes() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let h = host();
    let blink = BlinkState::new(&bundle, h.registry());
    assert_eq!(blink.targets().len(), 2);
    assert!(
        blink
            .targets()
            .contains(&h.registry().uid_of("ParamEyeLOpen").unwrap())
    );
    assert!(
        blink
            .targets()
            .contains(&h.registry().uid_of("ParamEyeROpen").unwrap())
    );
}

#[test]
fn blink_closes_to_the_parameter_minimum_and_skips_keyed_params() {
    let params = vec![
        ParamInfo {
            uid: 0,
            id: "ParamEyeLOpen".into(),
            min: 0.0,
            max: 1.9,
            default: 1.9,
        },
        ParamInfo {
            uid: 1,
            id: "ParamEyeROpen".into(),
            min: 0.0,
            max: 1.9,
            default: 1.9,
        },
    ];
    let mut h = ParamHost::new(params);
    let mut blink = BlinkState::new(&ModelBundle::default(), h.registry());
    let left = h.registry().uid_of("ParamEyeLOpen").unwrap();
    let right = h.registry().uid_of("ParamEyeROpen").unwrap();
    h.begin_frame();

    blink.blinking = true;
    blink.phase = BlinkTiming::default().duration * 0.5;
    assert_eq!(blink.factor(), 0.0, "fully closed at midpoint");
    let keyed: HashSet<u32> = [left].into_iter().collect();
    blink.apply(&mut h, &keyed, |_| 1.0);
    assert_eq!(h.get(left), 1.9, "keyed param untouched");
    assert_eq!(h.get(right), 0.0, "un-keyed eye reaches the closed value");
    assert_eq!(h.base(right), 1.9, "blink never writes base");
}

#[test]
fn blink_holds_the_closed_value_across_a_frame_step() {
    let params = vec![ParamInfo {
        uid: 0,
        id: "ParamEyeLOpen".into(),
        min: 0.0,
        max: 2.0,
        default: 1.0,
    }];
    let h = ParamHost::new(params);
    let mut blink = BlinkState::new(&ModelBundle::default(), h.registry());
    let duration = BlinkTiming::default().duration;
    blink.force_blink(duration * 0.35);
    assert!(blink.factor() > 0.0, "still closing before the hold");
    // 30 fps lands at 0.52 of the duration, past the exact midpoint.
    blink.force_blink(duration * 0.52);
    assert_eq!(
        blink.factor(),
        0.0,
        "closed hold catches a skipped midpoint"
    );
}

#[test]
fn blink_writes_the_parameter_minimum_when_it_is_not_zero() {
    let params = vec![ParamInfo {
        uid: 0,
        id: "ParamEyeLOpen".into(),
        min: -0.5,
        max: 1.0,
        default: 0.7,
    }];
    let mut h = ParamHost::new(params);
    let mut blink = BlinkState::new(&ModelBundle::default(), h.registry());
    h.begin_frame();
    blink.force_blink(BlinkTiming::default().duration * 0.5);
    blink.apply(&mut h, &HashSet::new(), |_| 1.0);
    assert!(
        (h.get(0) + 0.5).abs() < 1e-5,
        "closed value is the model minimum"
    );
}

#[test]
fn custom_timing_changes_blink_duration_and_interval() {
    let timing = BlinkTiming::from_millis(100, 500, 300);
    assert_eq!(timing.duration, 0.1);
    assert_eq!(timing.interval_min, 0.5);
    assert_eq!(timing.interval_max, 0.5, "max clamps to min");
    assert_eq!(BlinkTiming::from_millis(0, 0, 0).duration, 0.001);
}

#[test]
fn acquire_starts_a_fresh_interval_with_no_blink() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let h = host();
    let mut blink = BlinkState::new(&bundle, h.registry());
    blink.blinking = true;
    blink.phase = BlinkTiming::default().duration * 0.5;
    blink.reset_interval();
    assert_eq!(blink.factor(), 1.0);
    assert!(blink.delay >= blink.timing.interval_min);
    for _ in 0..100 {
        blink.step(0.01, true, false);
        assert_eq!(blink.factor(), 1.0, "no blink in the fresh interval");
    }
}

#[test]
fn blink_ends_after_its_duration_and_waits_again() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let h = host();
    let mut blink = BlinkState::new(&bundle, h.registry());
    blink.delay = 0.1;
    blink.step(0.11, true, false);
    assert!(blink.blinking);
    blink.step(blink.timing.duration * 0.5, false, false);
    assert!(blink.factor() < 0.01);
    blink.step(blink.timing.duration, false, false);
    assert!(!blink.blinking, "blink returns to the interval state");
    assert_eq!(blink.factor(), 1.0);
}
