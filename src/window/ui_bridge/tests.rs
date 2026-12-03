use super::*;

#[test]
fn egui_drives_global_keys_only_outside_windows() {
    assert!(egui_binding(&Keybind::parse("1").unwrap()));
    assert_eq!(
        egui_binding(&Keybind::parse("F9").unwrap()),
        cfg!(not(windows))
    );
}

#[test]
fn model_folder_opens_the_character_directory() {
    assert_eq!(
        WindowManager::character_folder(Path::new("assets")),
        PathBuf::from("assets/character")
    );
}

#[test]
fn texture_presets_cover_low_to_maximum() {
    assert_eq!(
        TEXTURE_PRESETS.map(|(size, _)| size),
        [1024, 2048, 2560, 4096, 8192]
    );
    assert!(TEXTURE_PRESETS[0].1.starts_with("Low"));
    assert!(TEXTURE_PRESETS[4].1.starts_with("Maximum"));
}

#[test]
fn texture_presets_stay_within_the_device_limit() {
    let sizes = |limit| {
        texture_presets(limit)
            .into_iter()
            .map(|(size, _)| size)
            .collect::<Vec<_>>()
    };
    assert_eq!(sizes(8192), [1024, 2048, 2560, 4096, 8192]);
    assert_eq!(sizes(4096), [1024, 2048, 2560, 4096]);
    assert_eq!(sizes(2048), [1024, 2048]);
    assert_eq!(sizes(1024), [1024]);
    assert_eq!(largest_texture_preset(4096), Some(4096));
    assert_eq!(largest_texture_preset(512), None);
}

#[test]
fn unsupported_texture_size_keeps_the_current_one() {
    assert_eq!(
        apply_texture_size(4096, 8192, 4096),
        Err("This GPU supports up to 4096 px; keeping 4096 px.".into())
    );
    assert_eq!(apply_texture_size(4096, 2048, 4096), Ok(2048));
}

#[test]
fn camera_preview_opens_sixteen_by_nine_and_never_below_the_minimum() {
    assert_eq!(requested_preview_size(480), (480, 270));
    assert_eq!(requested_preview_size(1280), (1280, 720));
    assert_eq!(requested_preview_size(120), (320, 180));
}

#[test]
fn clear_key_clears_expressions_and_a_new_key_replaces_it() {
    let f9 = Keybind::parse("F9").unwrap();
    let f10 = Keybind::parse("F10").unwrap();
    let mut defaults = std::collections::BTreeMap::new();
    defaults.insert(
        crate::settings::key_id("NaraXZ", "smile.exp.json"),
        f9.clone(),
    );
    let mut store = KeybindStore::load(std::collections::BTreeMap::new(), Some("F9".into()));
    store.rebuild_owners_with(&defaults);

    // The clear key wins over the expression sharing it and empties the
    // active list, leaving the model on its default state.
    let mut active = vec!["smile.exp.json".to_owned()];
    let effect = binding_effect(&store, &f9, Some("NaraXZ"));
    assert_eq!(effect, BindingEffect::ClearExpressions);
    assert!(apply_effect(&mut active, effect));
    assert!(active.is_empty());

    // After rebinding, the old key only toggles its expression and never
    // resets the list.
    store.set_clear_all(&f10).unwrap();
    let effect = binding_effect(&store, &f9, Some("NaraXZ"));
    assert_eq!(effect, BindingEffect::Toggle("smile.exp.json".into()));
    let mut active = Vec::new();
    assert!(apply_effect(&mut active, effect));
    assert_eq!(active, ["smile.exp.json"]);
    assert_eq!(
        binding_effect(&store, &f10, Some("NaraXZ")),
        BindingEffect::ClearExpressions
    );
}

#[test]
#[cfg(windows)]
fn explorer_selects_the_exact_file() {
    assert_eq!(
        explorer_select_argument(Path::new(r"C:\Argon\settings.toml")),
        std::ffi::OsString::from(r"/select,C:\Argon\settings.toml")
    );
}
