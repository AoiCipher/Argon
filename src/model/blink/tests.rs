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
fn blink_multiplies_current_value_and_skips_keyed_params() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let mut h = host();
    let mut blink = BlinkState::new(&bundle, h.registry());
    let left = h.registry().uid_of("ParamEyeLOpen").unwrap();
    let right = h.registry().uid_of("ParamEyeROpen").unwrap();
    h.begin_frame();

    blink.blinking = true;
    blink.phase = BlinkTiming::default().duration * 0.5;
    assert!(blink.factor() < 0.001, "fully closed at midpoint");
    let keyed: HashSet<u32> = [left].into_iter().collect();
    blink.apply(&mut h, &keyed, |_| 1.0);
    assert_eq!(h.get(left), 1.9, "keyed param untouched");
    assert!(h.get(right) < 0.01, "un-keyed eye closed");
    assert_eq!(h.base(right), 1.9, "blink never writes base");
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
