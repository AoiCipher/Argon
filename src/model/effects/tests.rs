use super::*;

#[test]
fn modes_and_debug_values_keep_their_rules() {
    assert_eq!(EffectModes::off().blink_weight(0.0), 0.0);
    assert_eq!(EffectModes::auto().blink_weight(0.0), 0.0);
    assert_eq!(EffectModes::auto().blink_weight(0.5), 0.5);
    assert_eq!(
        EffectModes::headless(EffectMode::Always).blink_weight(0.0),
        1.0
    );
    let base = ([true, true], 1.0, 1.0, [1.0, 1.0], [1.0, 1.0, 1.0, 1.0]);
    assert!(!values_changed(&base, &base));
    assert!(values_changed(
        &base,
        &([false, true], 1.0, 1.0, [1.0, 1.0], [1.0; 4])
    ));
    assert!(values_changed(
        &base,
        &([true, true], 2.0, 1.0, [1.0, 1.0], [1.0; 4])
    ));
    assert!(values_changed(
        &base,
        &([true, true], 1.0, 1.0, [1.0, 2.0], [1.0; 4])
    ));
    assert!(values_changed(
        &base,
        &([true, true], 1.0, 1.0, [1.0, 1.0], [2.0; 4])
    ));
}
