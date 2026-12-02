use std::collections::HashSet;

const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12;
const VK_LWIN: u16 = 0x5b;
const VK_RWIN: u16 = 0x5c;

pub(crate) fn pressed_names() -> HashSet<String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        pressed_names_with(|vk| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0)
    }
    #[cfg(not(windows))]
    {
        HashSet::new()
    }
}

/// Read the global key state. `is_down` receives a Windows virtual-key code,
/// so the same mapping can be checked without touching the real keyboard.
fn pressed_names_with(is_down: impl Fn(u16) -> bool) -> HashSet<String> {
    // Win-modified keys are not representable in a binding; never report a
    // bare Win press or let Win+K masquerade as K.
    if is_down(VK_LWIN) || is_down(VK_RWIN) {
        return HashSet::new();
    }
    let ctrl = is_down(VK_CONTROL);
    let alt = is_down(VK_MENU);
    let shift = is_down(VK_SHIFT);

    let mut keys: Vec<(&str, u16)> = vec![
        ("F1", 0x70),
        ("F2", 0x71),
        ("F3", 0x72),
        ("F4", 0x73),
        ("F5", 0x74),
        ("F6", 0x75),
        ("F7", 0x76),
        ("F8", 0x77),
        ("F9", 0x78),
        ("F10", 0x79),
        ("F11", 0x7a),
        ("F12", 0x7b),
        ("Num0", 0x60),
        ("Num1", 0x61),
        ("Num2", 0x62),
        ("Num3", 0x63),
        ("Num4", 0x64),
        ("Num5", 0x65),
        ("Num6", 0x66),
        ("Num7", 0x67),
        ("Num8", 0x68),
        ("Num9", 0x69),
        ("Delete", 0x2e),
        ("Backspace", 0x08),
        ("Insert", 0x2d),
        ("Home", 0x24),
        ("End", 0x23),
        ("PageUp", 0x21),
        ("PageDown", 0x22),
        ("Up", 0x26),
        ("Down", 0x28),
        ("Left", 0x25),
        ("Right", 0x27),
    ];
    if ctrl || alt || shift {
        for (name, vk) in [
            ("0", 0x30),
            ("1", 0x31),
            ("2", 0x32),
            ("3", 0x33),
            ("4", 0x34),
            ("5", 0x35),
            ("6", 0x36),
            ("7", 0x37),
            ("8", 0x38),
            ("9", 0x39),
            ("A", 0x41),
            ("B", 0x42),
            ("C", 0x43),
            ("D", 0x44),
            ("E", 0x45),
            ("F", 0x46),
            ("G", 0x47),
            ("H", 0x48),
            ("I", 0x49),
            ("J", 0x4a),
            ("K", 0x4b),
            ("L", 0x4c),
            ("M", 0x4d),
            ("N", 0x4e),
            ("O", 0x4f),
            ("P", 0x50),
            ("Q", 0x51),
            ("R", 0x52),
            ("S", 0x53),
            ("T", 0x54),
            ("U", 0x55),
            ("V", 0x56),
            ("W", 0x57),
            ("X", 0x58),
            ("Y", 0x59),
            ("Z", 0x5a),
        ] {
            keys.push((name, vk));
        }
    }

    let mut names = HashSet::new();
    for (name, vk) in keys {
        if !is_down(vk) {
            continue;
        }
        let mut parts = Vec::new();
        if ctrl {
            parts.push("Ctrl");
        }
        if alt {
            parts.push("Alt");
        }
        if shift {
            parts.push("Shift");
        }
        parts.push(name);
        names.insert(parts.join("+"));
    }
    names
}

#[cfg(test)]
mod tests {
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
}
