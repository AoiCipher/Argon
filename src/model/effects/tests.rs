use super::*;

#[test]
fn modes_keep_their_weight_and_tracking_rule() {
    assert_eq!(EffectModes::off().blink_weight(0.0), 0.0);
    assert_eq!(EffectModes::auto().blink_weight(0.0), 0.0);
    assert_eq!(EffectModes::auto().blink_weight(0.5), 0.5);
    assert_eq!(
        EffectModes::headless(EffectMode::Always).blink_weight(0.0),
        1.0
    );
}
