use super::*;

fn down(vks: &[u16]) -> impl Fn(u16) -> bool + '_ {
    |vk| vks.contains(&vk)
}

#[test]
fn bare_modifiers_are_not_hotkeys() {
    assert!(pressed_names_with(down(&[VK_CONTROL])).is_empty());
    assert!(pressed_names_with(down(&[VK_SHIFT])).is_empty());
    assert!(pressed_names_with(down(&[VK_MENU])).is_empty());
    assert!(pressed_names_with(down(&[VK_LWIN])).is_empty());
    assert!(pressed_names_with(down(&[VK_RWIN])).is_empty());
}

#[test]
fn function_numpad_and_modified_keys_are_reported_by_name() {
    let names = pressed_names_with(down(&[0x70]));
    assert_eq!(names, HashSet::from(["F1".to_owned()]));
    assert_eq!(
        pressed_names_with(down(&[0x61])),
        HashSet::from(["Num1".to_owned()])
    );
    let names = pressed_names_with(down(&[VK_CONTROL, 0x4b]));
    assert_eq!(names, HashSet::from(["Ctrl+K".to_owned()]));
    assert!(!names.iter().any(|name| name.contains("CONTROL")));
}

#[test]
fn windows_key_combinations_are_ignored() {
    assert!(pressed_names_with(down(&[VK_LWIN, 0x4b])).is_empty());
    assert!(pressed_names_with(down(&[VK_RWIN, 0x70])).is_empty());
}
