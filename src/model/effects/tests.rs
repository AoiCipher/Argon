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
    assert_eq!(eyes_state(false, [false, false]), EyesState::Idle);
    assert_eq!(eyes_state(true, [true, true]), EyesState::Tracked);
    assert_eq!(eyes_state(true, [true, false]), EyesState::Invalid);
    assert!(eye_collapsed(EyesState::Tracked, false, [0.0, 1.0]));
    assert!(!eye_collapsed(EyesState::Tracked, true, [0.0, 1.0]));
    assert!(!eye_collapsed(EyesState::Invalid, false, [0.0, 1.0]));
    assert!(!eye_collapsed(EyesState::Tracked, false, [1.0, 1.0]));
}
