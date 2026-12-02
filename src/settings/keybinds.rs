//! Expression keybinds. Overrides live in `keybinds.toml`; model sidecar
//! hotkeys supply defaults so a fresh install already has useful keys.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::platform::pressed_names;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Keybind {
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Default for Keybind {
    fn default() -> Self {
        Self {
            key: String::new(),
            ctrl: false,
            alt: false,
            shift: false,
        }
    }
}

impl Keybind {
    pub fn display(&self) -> String {
        if self.key.is_empty() {
            return "Set key".into();
        }
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(self.key.as_str());
        parts.join("+")
    }

    /// The label shown on a key button. Bare letters and digits only work while
    /// Argon has focus, so the row says so instead of implying a global hotkey.
    pub fn label(&self) -> String {
        if self.focus_only() {
            format!("{} (focus only)", self.display())
        } else {
            self.display()
        }
    }

    /// Persisted form. Empty is distinct from "no override": it disables a default.
    fn serialized(&self) -> String {
        if self.key.is_empty() {
            String::new()
        } else {
            self.display()
        }
    }

    pub fn from_egui(key: egui::Key, modifiers: &egui::Modifiers) -> Self {
        if Self::is_modifier(key.name()) {
            return Self::default();
        }
        Self {
            // egui reports both the number row and the numpad as `Num1`, so a
            // key captured in the window is always a focus-only digit.
            key: Self::normalize(key.name()),
            ctrl: modifiers.ctrl,
            alt: modifiers.alt,
            shift: modifiers.shift,
        }
    }

    /// Translate a VTS `Triggers.Trigger1` value, falling back to a generated
    /// function key when the sidecar left it blank. `N1` means numpad 1, which
    /// is safe to hold system-wide; a bare `1` would not be.
    pub fn from_trigger(trigger: &str, position: usize) -> Self {
        let key = match trigger.trim() {
            "" => format!("F{}", (position + 1).clamp(1, 12)),
            value => Self::normalize(value),
        };
        Self {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        let mut parts = value
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty());
        let mut binding = Keybind::default();
        let mut key = None;
        for part in parts.by_ref() {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => binding.ctrl = true,
                "alt" => binding.alt = true,
                "shift" => binding.shift = true,
                other if Self::is_modifier(other) => return None,
                other => key = Some(Self::normalize(other)),
            }
        }
        binding.key = key?;
        (!binding.key.is_empty()).then_some(binding)
    }

    fn is_modifier(value: &str) -> bool {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "ctrl"
                | "control"
                | "shift"
                | "alt"
                | "win"
                | "windows"
                | "super"
                | "meta"
                | "command"
                | "controlleft"
                | "controlright"
                | "shiftleft"
                | "shiftright"
                | "altleft"
                | "altright"
                | "superleft"
                | "superright"
        )
    }

    fn normalize(value: &str) -> String {
        let value = value.trim();
        let lower = value.to_ascii_lowercase();
        let digits = lower
            .strip_prefix("numpad")
            .or_else(|| lower.strip_prefix("num"))
            .or_else(|| lower.strip_prefix('n'))
            .filter(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()));
        if let Some(rest) = digits {
            return format!("Num{rest}");
        }
        match lower.as_str() {
            "space" | "spacebar" => "Space".into(),
            "delete" | "del" => "Delete".into(),
            "backspace" => "Backspace".into(),
            "insert" => "Insert".into(),
            "home" => "Home".into(),
            "end" => "End".into(),
            "pageup" | "pgup" => "PageUp".into(),
            "pagedown" | "pgdn" => "PageDown".into(),
            "arrowup" | "up" => "Up".into(),
            "arrowdown" | "down" => "Down".into(),
            "arrowleft" | "left" => "Left".into(),
            "arrowright" | "right" => "Right".into(),
            _ => value.to_uppercase(),
        }
    }

    /// A bare letter, digit, or space can only be read while Argon has focus.
    /// Never register one as a system-wide hotkey.
    pub fn focus_only(&self) -> bool {
        if self.ctrl || self.alt || self.shift {
            return false;
        }
        self.key == "Space"
            || (self.key.len() == 1 && self.key.bytes().all(|byte| byte.is_ascii_alphanumeric()))
    }

    pub fn global_safe(&self) -> bool {
        !self.key.is_empty() && !self.focus_only()
    }
}

impl Default for KeybindStore {
    fn default() -> Self {
        Self {
            overrides: BTreeMap::new(),
            owners: HashMap::new(),
            pressed: HashSet::new(),
            clear_all: Keybind {
                key: "Delete".into(),
                ctrl: true,
                alt: false,
                shift: true,
            },
        }
    }
}

#[derive(Debug)]
pub(crate) struct KeybindStore {
    overrides: BTreeMap<String, String>,
    /// Model id and expression file for every binding, including sidecar
    /// defaults. One key can own several rows; every one of them is flagged.
    owners: HashMap<String, Vec<(String, String)>>,
    pressed: HashSet<String>,
    clear_all: Keybind,
}

impl KeybindStore {
    pub fn load(overrides: BTreeMap<String, String>, clear_all: Option<String>) -> Self {
        let mut store = Self {
            overrides,
            ..Self::default()
        };
        if let Some(value) = clear_all
            && let Some(binding) = Keybind::parse(&value)
            && binding.global_safe()
        {
            store.clear_all = binding;
        }
        store
    }

    pub fn overrides(&self) -> &BTreeMap<String, String> {
        &self.overrides
    }

    pub fn clear_all(&self) -> &Keybind {
        &self.clear_all
    }

    pub fn set_clear_all(&mut self, binding: &Keybind) -> Result<(), String> {
        if !binding.global_safe() {
            return Err(
                "Use a function key, numpad key, or a key with Ctrl, Alt, or Shift.".into(),
            );
        }
        self.clear_all = binding.clone();
        Ok(())
    }

    pub fn binding(
        &self,
        model: &str,
        file: &str,
        defaults: &BTreeMap<String, Keybind>,
    ) -> Keybind {
        let id = key_id(model, file);
        if let Some(value) = self.overrides.get(&id) {
            // An empty override deliberately disables a sidecar default.
            return Keybind::parse(value).unwrap_or_default();
        }
        defaults.get(&id).cloned().unwrap_or_default()
    }

    /// The first row currently bound to this key, if any.
    pub fn owner(&self, binding: &Keybind) -> Option<(String, String)> {
        self.owners
            .get(&binding.display())
            .and_then(|owners| owners.first().cloned())
    }

    /// Every other row using this key, so each side of a duplicate is flagged.
    pub fn conflicts(&self, model: &str, file: &str, binding: &Keybind) -> Vec<(String, String)> {
        if binding.key.is_empty() {
            return Vec::new();
        }
        self.owners
            .get(&binding.display())
            .map(|owners| {
                owners
                    .iter()
                    .filter(|owner| owner.0 != model || owner.1 != file)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Returns the owner of an already-used binding, if it is not this row.
    pub fn conflict(&self, model: &str, file: &str, binding: &Keybind) -> Option<(String, String)> {
        self.conflicts(model, file, binding).into_iter().next()
    }

    pub fn set(
        &mut self,
        model: &str,
        file: &str,
        binding: &Keybind,
        defaults: &BTreeMap<String, Keybind>,
    ) -> Result<(), (String, String)> {
        if let Some(owner) = self.conflict(model, file, binding) {
            return Err(owner);
        }
        let id = key_id(model, file);
        let default = defaults.get(&id);
        if default == Some(binding) || (default.is_none() && binding.key.is_empty()) {
            self.overrides.remove(&id);
        } else {
            self.overrides.insert(id, binding.serialized());
        }
        self.rebuild_owners_with(defaults);
        Ok(())
    }

    pub fn rebuild_owners_with(&mut self, defaults: &BTreeMap<String, Keybind>) {
        self.owners.clear();
        for (id, binding) in defaults {
            // An override wins even when it is empty (a disabled default).
            if self.overrides.contains_key(id) {
                continue;
            }
            self.add_owner(binding, id);
        }
        for (id, value) in self.overrides.clone() {
            if let Some(binding) = Keybind::parse(&value) {
                self.add_owner(&binding, &id);
            }
        }
    }

    fn add_owner(&mut self, binding: &Keybind, id: &str) {
        if binding.key.is_empty() {
            return;
        }
        self.owners
            .entry(binding.display())
            .or_default()
            .push(parse_owner(id));
    }

    /// Global key state, polled by the window manager. Windows can read async
    /// key state without focus; other platforms leave in-app keys to egui.
    pub fn poll_global(&mut self) -> Vec<Keybind> {
        self.poll(pressed_names())
    }

    fn poll(&mut self, now: HashSet<String>) -> Vec<Keybind> {
        let fresh: Vec<_> = now
            .iter()
            .filter(|name| !self.pressed.contains(*name))
            .cloned()
            .collect();
        self.pressed = now;
        fresh
            .into_iter()
            .filter_map(|name| Keybind::parse(&name))
            .filter(Keybind::global_safe)
            .collect()
    }
}

pub(crate) fn key_id(model: &str, file: &str) -> String {
    format!("{model}|{file}")
}

fn parse_owner(id: &str) -> (String, String) {
    match id.split_once('|') {
        Some((model, file)) => (model.to_owned(), file.to_owned()),
        None => (id.to_owned(), String::new()),
    }
}

#[cfg(test)]
mod tests {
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
        defaults.insert(key_id("NaraXZ", "a.exp3.json"), first.clone());
        defaults.insert(key_id("NaraXZ", "b.exp3.json"), second);
        let mut store = KeybindStore::load(BTreeMap::new(), None);
        store.rebuild_owners_with(&defaults);
        assert_eq!(
            store.conflict("NaraXZ", "b.exp3.json", &first),
            Some(("NaraXZ".into(), "a.exp3.json".into()))
        );
        assert!(
            store
                .set("NaraXZ", "b.exp3.json", &first, &defaults)
                .is_err()
        );
        let custom = Keybind {
            key: "K".into(),
            ctrl: true,
            alt: false,
            shift: false,
        };
        store
            .set("NaraXZ", "b.exp3.json", &custom, &defaults)
            .unwrap();
        assert_eq!(store.binding("NaraXZ", "b.exp3.json", &defaults), custom);
        assert_eq!(store.binding("NaraXZ", "a.exp3.json", &defaults), first);

        // Moving a key off a default row must disable that default, not just
        // delete an override that was never written.
        store
            .set("NaraXZ", "a.exp3.json", &Keybind::default(), &defaults)
            .unwrap();
        assert!(
            store
                .set("NaraXZ", "b.exp3.json", &first, &defaults)
                .is_ok()
        );
        assert_eq!(store.binding("NaraXZ", "b.exp3.json", &defaults), first);
        assert_eq!(
            store.binding("NaraXZ", "a.exp3.json", &defaults),
            Keybind::default()
        );
        assert_eq!(
            store.owner(&first),
            Some(("NaraXZ".into(), "b.exp3.json".into()))
        );
    }

    #[test]
    fn duplicate_defaults_flag_both_rows() {
        let key = Keybind::from_trigger("N2", 0);
        let mut defaults = BTreeMap::new();
        defaults.insert(key_id("NaraXZ", "a.exp3.json"), key.clone());
        defaults.insert(key_id("NaraXZ", "b.exp3.json"), key.clone());
        let mut store = KeybindStore::load(BTreeMap::new(), None);
        store.rebuild_owners_with(&defaults);
        assert_eq!(store.conflicts("NaraXZ", "a.exp3.json", &key).len(), 1);
        assert_eq!(store.conflicts("NaraXZ", "b.exp3.json", &key).len(), 1);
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
        defaults.insert(key_id("NaraXZ", "a.exp3.json"), key.clone());
        let mut store = KeybindStore::load(BTreeMap::new(), None);
        store.rebuild_owners_with(&defaults);
        let pressed = HashSet::from(["Ctrl+K".to_owned()]);
        assert_eq!(store.poll(pressed.clone()), vec![key.clone()]);
        assert!(store.poll(pressed).is_empty());
        assert!(store.poll(HashSet::new()).is_empty());
        assert_eq!(store.poll(HashSet::from(["Ctrl+K".to_owned()])), vec![key]);
    }
}
