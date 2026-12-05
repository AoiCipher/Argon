use super::*;

#[test]
fn sidecar_defaults_are_numpad_or_function_keys() {
    assert_eq!(Keybind::from_trigger("N1", 0).display(), "Num1");
    assert_eq!(Keybind::from_trigger("", 4).display(), "F5");
    assert!(Keybind::from_trigger("N1", 0).global_safe());
    assert!(!Keybind::from_trigger("1", 0).global_safe());
    assert!(Keybind::from_trigger("1", 0).focus_only());
}

#[test]
fn trigger_defaults_find_the_owner_and_can_move_a_key() {
    let first = Keybind::from_trigger("N1", 0);
    let second = Keybind::from_trigger("", 4);
    let mut defaults = BTreeMap::new();
    defaults.insert(key_id("sample-c", "a.exp3.json"), first.clone());
    defaults.insert(key_id("sample-c", "b.exp3.json"), second);
    let mut store = KeybindStore::load(BTreeMap::new(), None);
    store.rebuild_owners_with(&defaults);
    assert_eq!(
        store.conflict("sample-c", "b.exp3.json", &first),
        Some(("sample-c".into(), "a.exp3.json".into()))
    );
    assert!(
        store
            .set("sample-c", "b.exp3.json", &first, &defaults)
            .is_err()
    );
    let custom = Keybind {
        key: "K".into(),
        ctrl: true,
        alt: false,
        shift: false,
    };
    store
        .set("sample-c", "b.exp3.json", &custom, &defaults)
        .unwrap();
    assert_eq!(store.binding("sample-c", "b.exp3.json", &defaults), custom);
    assert_eq!(store.binding("sample-c", "a.exp3.json", &defaults), first);

    // Moving a key off a default row must disable that default, not just
    // delete an override that was never written.
    store
        .set("sample-c", "a.exp3.json", &Keybind::default(), &defaults)
        .unwrap();
    assert!(
        store
            .set("sample-c", "b.exp3.json", &first, &defaults)
            .is_ok()
    );
    assert_eq!(store.binding("sample-c", "b.exp3.json", &defaults), first);
    assert_eq!(
        store.binding("sample-c", "a.exp3.json", &defaults),
        Keybind::default()
    );
    assert_eq!(
        store.owner(&first),
        Some(("sample-c".into(), "b.exp3.json".into()))
    );
}

#[test]
fn duplicate_defaults_flag_both_rows() {
    let key = Keybind::from_trigger("N2", 0);
    let mut defaults = BTreeMap::new();
    defaults.insert(key_id("sample-c", "a.exp3.json"), key.clone());
    defaults.insert(key_id("sample-c", "b.exp3.json"), key.clone());
    let mut store = KeybindStore::load(BTreeMap::new(), None);
    store.rebuild_owners_with(&defaults);
    assert_eq!(store.conflicts("sample-c", "a.exp3.json", &key).len(), 1);
    assert_eq!(store.conflicts("sample-c", "b.exp3.json", &key).len(), 1);
}

#[test]
fn bare_keys_are_never_global_and_clear_all_has_its_own_key() {
    assert!(!Keybind::parse("1").unwrap().global_safe());
    assert!(!Keybind::parse("A").unwrap().global_safe());
    assert!(Keybind::parse("F1").unwrap().global_safe());
    assert!(Keybind::parse("Num1").unwrap().global_safe());
    assert!(Keybind::parse("Ctrl+K").unwrap().global_safe());
    let mut store = KeybindStore::load(BTreeMap::new(), None);
    assert_eq!(store.clear_all().display(), "Ctrl+Shift+Delete");
    assert!(store.set_clear_all(&Keybind::parse("1").unwrap()).is_err());
    assert!(store.set_clear_all(&Keybind::parse("F9").unwrap()).is_ok());
    assert_eq!(store.clear_all().display(), "F9");
}

#[test]
fn bare_modifiers_are_not_captured_or_parsed() {
    assert_eq!(
        Keybind::from_egui(egui::Key::ControlLeft, &egui::Modifiers::default()),
        Keybind::default()
    );
    assert_eq!(
        Keybind::from_egui(egui::Key::SuperLeft, &egui::Modifiers::default()),
        Keybind::default()
    );
    assert_eq!(
        Keybind::from_egui(
            egui::Key::K,
            &egui::Modifiers {
                ctrl: true,
                ..Default::default()
            }
        )
        .display(),
        "Ctrl+K"
    );
    assert!(Keybind::parse("Ctrl+CONTROLLEFT").is_none());
    assert!(Keybind::parse("Win").is_none());
}

#[test]
fn global_poll_emits_each_press_once() {
    let key = Keybind::parse("Ctrl+K").unwrap();
    let mut defaults = BTreeMap::new();
    defaults.insert(key_id("sample-c", "a.exp3.json"), key.clone());
    let mut store = KeybindStore::load(BTreeMap::new(), None);
    store.rebuild_owners_with(&defaults);
    let pressed = HashSet::from(["Ctrl+K".to_owned()]);
    assert_eq!(store.poll(pressed.clone()), vec![key.clone()]);
    assert!(store.poll(pressed).is_empty());
    assert!(store.poll(HashSet::new()).is_empty());
    assert_eq!(store.poll(HashSet::from(["Ctrl+K".to_owned()])), vec![key]);
}
