use super::file::{load_keybinds, load_session};
use super::store::{Settings, load, load_or_create, save, save_file};
use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "argon-settings-{}-{unique}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join("settings.toml")
    }

    fn state(&self) -> PathBuf {
        self.0.join("state.toml")
    }

    fn keybinds(&self) -> PathBuf {
        self.0.join("keybinds.toml")
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn face_model_round_trips_as_a_top_level_string() {
    let dir = Temp::new();
    let settings = Settings {
        model: "hiyori/hiyori.onnx".into(),
        ..Settings::default()
    };
    save(&settings, &dir.file());
    let text = std::fs::read_to_string(dir.file()).unwrap();
    assert!(text.contains("model = \"hiyori/hiyori.onnx\""), "{text}");
    let (loaded, found, warnings) = load(&dir.file());
    assert!(found && warnings.is_empty(), "{warnings:?}");
    assert_eq!(loaded.model, "hiyori/hiyori.onnx");
}

#[test]
fn shipped_default_file_is_complete_and_matches_code_defaults() {
    let dir = Temp::new();
    save_file(&Settings::default(), &dir.file()).unwrap();
    let text = std::fs::read_to_string(dir.file()).unwrap();
    assert!(!text.contains("# Setting for "), "{text}");
    assert!(!text.contains("last_character"), "{text}");
    assert!(!text.contains("camera_on"), "{text}");
    assert!(!text.contains("onnx_provider"), "{text}");
    let lines: Vec<_> = text.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        if line.contains(" = ") {
            assert!(
                index > 0 && lines[index - 1].trim_start().starts_with('#'),
                "missing comment above {line}"
            );
        }
    }
    let (loaded, found, warnings) = load(&dir.file());
    assert!(found && warnings.is_empty(), "{warnings:?}");
    assert_eq!(loaded, Settings::default());
}

#[test]
fn camera_preview_defaults_to_480x270_and_rejects_zero() {
    let settings = Settings::default();
    assert_eq!(settings.camera.preview_width, 480);
    assert_eq!(settings.camera.preview_height, 270);
    assert_eq!(settings.camera.preview_x, None);
    assert_eq!(settings.camera.preview_y, None);

    let dir = Temp::new();
    std::fs::write(
        dir.file(),
        "version = 1\n[camera]\npreview_width = 0\npreview_height = 0\n",
    )
    .unwrap();
    let (loaded, _, warnings) = load(&dir.file());
    assert!(
        warnings.iter().any(|w| w.contains("preview size")),
        "{warnings:?}"
    );
    assert_eq!(loaded.camera.preview_width, 480);
    assert_eq!(loaded.camera.preview_height, 270);
}

#[test]
fn camera_preview_position_round_trips() {
    let dir = Temp::new();
    let mut settings = Settings::default();
    settings.camera.preview_x = Some(120);
    settings.camera.preview_y = Some(-40);
    save(&settings, &dir.file());
    let (loaded, _, warnings) = load(&dir.file());
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(loaded.camera.preview_x, Some(120));
    assert_eq!(loaded.camera.preview_y, Some(-40));
}

#[test]
fn patch_writes_preserve_hand_edits_and_drop_legacy_keys() {
    let dir = Temp::new();
    let original = "\
# My portable rig
version = 1

# old logo toggle
hide_logo = true
last_character = \"NaraXZ\"
camera_on = true
onnx_provider = \"cpu\"

[custom]
note = \"keep me\"

[last_camera]
index = 3
name = \"Webcam\"

[renderer]
# My own note
show_fps = true

[effects]
auto_breath = \"always\"
";
    std::fs::write(dir.file(), original).unwrap();
    let (mut settings, found, warnings) = load(&dir.file());
    assert!(found, "{warnings:?}");
    assert!(settings.camera.on);
    assert_eq!(settings.gpu.landmarker, "cpu");
    settings.renderer.low_fps_threshold = 24;
    save(&settings, &dir.file());
    let text = std::fs::read_to_string(dir.file()).unwrap();
    assert!(text.contains("# My portable rig"), "{text}");
    assert!(text.contains("[custom]\nnote = \"keep me\""), "{text}");
    assert!(text.contains("# My own note"), "{text}");
    assert!(!text.contains("hide_logo"), "{text}");
    assert!(!text.contains("# old logo toggle"), "{text}");
    assert!(!text.contains("[last_camera]"), "{text}");
    assert!(!text.contains("auto_breath"), "{text}");
    assert!(!text.contains("camera_on"), "{text}");
    assert!(!text.contains("onnx_provider"), "{text}");
    assert!(text.contains("low_fps_threshold = 24"), "{text}");
    let (loaded, _, warnings) = load(&dir.file());
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(loaded, settings);
}

#[test]
fn legacy_selections_migrate_to_state_toml_once() {
    let dir = Temp::new();
    std::fs::write(
        dir.file(),
        "version = 1\nlast_character = \"hiyori_vts\"\nlast_landmarker = \"mediapipe\"\n[character]\nid = \"cheetah\"\n[last_camera]\nindex = 2\nname = \"USB Camera\"\n",
    )
    .unwrap();
    let (_, warnings) = load_or_create(&dir.file());
    assert!(warnings.is_empty(), "{warnings:?}");
    let session = load_session(&dir.state());
    assert_eq!(session.last_character.as_deref(), Some("hiyori_vts"));
    assert_eq!(session.last_landmarker.as_deref(), Some("mediapipe"));
    assert_eq!(session.last_camera.index, Some(2));
    assert_eq!(session.last_camera.name.as_deref(), Some("USB Camera"));
    let text = std::fs::read_to_string(dir.file()).unwrap();
    assert!(!text.contains("last_character"), "{text}");
    assert!(!text.contains("id = \"cheetah\""), "{text}");
    assert!(dir.keybinds().is_file());

    // A user-edited state file is not overwritten by the next migration.
    std::fs::write(dir.state(), "last_character = \"NaraXZ\"\n").unwrap();
    let _ = load_or_create(&dir.file());
    assert_eq!(
        load_session(&dir.state()).last_character.as_deref(),
        Some("NaraXZ")
    );
}

#[test]
fn bad_values_fall_back_and_name_the_full_key() {
    let dir = Temp::new();
    std::fs::write(
        dir.file(),
        "version = 1\n[renderer]\nlow_fps_threshold = \"fast\"\n[tracking]\neye_close_raw = \"closed\"\n",
    )
    .unwrap();
    let (settings, _, warnings) = load(&dir.file());
    assert_eq!(settings.renderer.low_fps_threshold, 24);
    assert_eq!(settings.tracking.eye_close_raw, 0.10);
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("renderer.low_fps_threshold")),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("tracking.eye_close_raw")),
        "{warnings:?}"
    );
    // The bad values never stop a later save.
    save(&settings, &dir.file());
    assert!(load(&dir.file()).2.is_empty());
}

#[test]
fn first_launch_creates_all_three_files() {
    let dir = Temp::new();
    let (settings, warnings) = load_or_create(&dir.file());
    assert_eq!(settings, Settings::default());
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(dir.file().is_file() && dir.state().is_file() && dir.keybinds().is_file());
    assert_eq!(load(&dir.file()).0, Settings::default());
}

#[test]
fn factory_reset_replaces_settings_and_side_files() {
    let dir = Temp::new();
    std::fs::write(dir.file(), "version = 2\n").unwrap();
    std::fs::write(dir.state(), "last_character = \"old\"\n").unwrap();
    std::fs::write(dir.keybinds(), "[expressions]\na = \"K\"\n").unwrap();
    factory_reset(&dir.file()).unwrap();
    assert_eq!(load(&dir.file()).0, Settings::default());
    assert_eq!(load_session(&dir.state()), SessionFile::default());
    assert!(load_keybinds(&dir.keybinds()).expressions.is_empty());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 3);
}

#[test]
fn corrupt_file_is_preserved_on_load_and_backed_up_on_save() {
    let dir = Temp::new();
    let corrupt = b"debug = [";
    std::fs::write(dir.file(), corrupt).unwrap();
    std::fs::write(dir.0.join("settings.toml.corrupt"), "older backup").unwrap();
    let (settings, found, warnings) = load(&dir.file());
    assert_eq!(settings, Settings::default());
    assert!(found);
    assert_eq!(warnings.len(), 1);
    assert_eq!(std::fs::read(dir.file()).unwrap(), corrupt);
    save_file(&settings, &dir.file()).unwrap();
    assert_eq!(
        std::fs::read(dir.0.join("settings.toml.corrupt")).unwrap(),
        corrupt
    );
    assert!(load(&dir.file()).2.is_empty());
}

#[test]
fn unsupported_version_is_not_overwritten() {
    let dir = Temp::new();
    let original = "version = 2\ndebug = true\n";
    std::fs::write(dir.file(), original).unwrap();
    let (settings, _, warnings) = load(&dir.file());
    assert_eq!(settings, Settings::default());
    assert_eq!(warnings.len(), 1);
    assert!(save_file(&settings, &dir.file()).is_err());
    assert_eq!(std::fs::read_to_string(dir.file()).unwrap(), original);
}

#[test]
fn save_creates_missing_directory_and_failure_does_not_panic() {
    let dir = Temp::new();
    let nested = dir.0.join("nested/settings.toml");
    save_file(&Settings::default(), &nested).unwrap();
    assert!(nested.is_file());
    let obstruction = dir.0.join("file");
    std::fs::write(&obstruction, "keep").unwrap();
    let blocked = obstruction.join("settings.toml");
    assert!(save_file(&Settings::default(), &blocked).is_err());
    save(&Settings::default(), &blocked);
    assert_eq!(std::fs::read_to_string(obstruction).unwrap(), "keep");
}

#[test]
fn tracking_defaults_match_the_release_gate_settings() {
    let tracking = Settings::default().tracking;
    assert_eq!(tracking.lose_grace_ms, 150);
    assert_eq!(tracking.min_face_area, 0.01);
    assert_eq!(tracking.max_face_area, 0.9);
    assert_eq!(tracking.min_eye_face_ratio, 0.35);
    assert_eq!(tracking.max_eye_face_ratio, 0.85);
    assert_eq!(tracking.max_head_deg_per_s, 900.0);
    assert_eq!(tracking.max_channel_jump, 0.6);
    assert_eq!(tracking.dropout_hold_ms, 250);
    assert_eq!(tracking.stale_ms, 500);
    assert_eq!(tracking.ramp_in_ms, 0);
    assert_eq!(tracking.ramp_out_ms, 500);
    assert_eq!(tracking.eye_close_raw, 0.10);
    assert!(tracking.infer_body);
}

#[test]
fn balanced_defaults_stay_inside_the_gpu_budget() {
    let settings = Settings::default();
    assert_eq!(settings.performance.tracking_fps, 10);
    assert_eq!(settings.performance.render_fps, 30);
    assert_eq!(settings.performance.idle_render_fps, 30);
    assert_eq!(settings.performance.preview_fps, 30);
    assert_eq!(settings.renderer.low_fps_threshold, 24);
    assert_eq!(settings.render.max_texture_size, 4096);
}

#[test]
fn render_defaults_are_stable() {
    let render = Settings::default().render;
    assert_eq!(render.max_texture_size, 4096);
    assert_eq!(render.resize_debounce_ms, 150);
    assert_eq!(render.anisotropy, 4);
}

#[test]
fn legacy_texture_keys_migrate_to_one_setting() {
    let dir = Temp::new();
    std::fs::write(
        dir.file(),
        "version = 1\n[gpu]\nmax_texture_dim = 2048\n[render]\nmax_render_height = 2160\n",
    )
    .unwrap();
    let (settings, _, warnings) = load(&dir.file());
    assert_eq!(settings.render.max_texture_size, 2048);
    assert!(
        warnings.iter().any(|w| w.contains("gpu.max_texture_dim")),
        "{warnings:?}"
    );
    save(&settings, &dir.file());
    let text = std::fs::read_to_string(dir.file()).unwrap();
    assert!(text.contains("max_texture_size = 2048"), "{text}");
    assert!(!text.contains("max_texture_dim"), "{text}");
    assert!(!text.contains("max_render_height"), "{text}");

    // A canonical value wins over a stale old key.
    std::fs::write(
        dir.file(),
        "version = 1\n[gpu]\nmax_texture_dim = 8192\n[render]\nmax_texture_size = 1024\n",
    )
    .unwrap();
    let (settings, _, _) = load(&dir.file());
    assert_eq!(settings.render.max_texture_size, 1024);
}

#[test]
fn legacy_render_height_migrates_when_texture_dim_is_absent() {
    let dir = Temp::new();
    std::fs::write(
        dir.file(),
        "version = 1\n[render]\nmax_render_height = 2560\n",
    )
    .unwrap();
    let (settings, _, warnings) = load(&dir.file());
    assert_eq!(settings.render.max_texture_size, 2560);
    assert!(
        warnings.iter().any(|w| w.contains("max_render_height")),
        "{warnings:?}"
    );
}

#[test]
fn zero_texture_size_falls_back_to_the_default() {
    let dir = Temp::new();
    std::fs::write(dir.file(), "version = 1\n[render]\nmax_texture_size = 0\n").unwrap();
    let (settings, _, warnings) = load(&dir.file());
    assert_eq!(settings.render.max_texture_size, 4096);
    assert!(
        warnings.iter().any(|w| w.contains("max_texture_size")),
        "{warnings:?}"
    );
}

#[test]
fn nested_sections_round_trip_without_warnings() {
    let dir = Temp::new();
    let settings = Settings {
        debug: true,
        debug_settings: DebugSettings {
            profile: true,
            tracking_metrics: true,
            tracking_probe: true,
        },
        tracking: TrackingSettings {
            min_detection_confidence: 0.7,
            stale_ms: 900,
            roi_smoothing: false,
            filter: FilterSettings {
                preset: "high".into(),
                head_min_cutoff: Some(0.4),
                ..FilterSettings::default()
            },
            ..TrackingSettings::default()
        },
        performance: super::store::PerformanceSettings {
            tracking_fps: 24,
            render_fps: 90,
            idle_render_fps: 20,
            preview_fps: 10,
        },
        renderer: super::store::RendererSettings {
            show_fps: true,
            ..Default::default()
        },
        ..Settings::default()
    };
    save_file(&settings, &dir.file()).unwrap();
    let (loaded, _, warnings) = load(&dir.file());
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(loaded, settings);
}

fn camera(index: u32, name: &str) -> crate::ort::source::DeviceInfo {
    crate::ort::source::DeviceInfo {
        index,
        name: name.into(),
        description: String::new(),
    }
}

#[test]
fn startup_decision_prefers_a_configured_request() {
    let saved = LastCamera {
        index: Some(0),
        name: Some("Cam".into()),
    };
    let devices = vec![camera(0, "Cam")];
    assert_eq!(
        startup_decision(true, false, 2, &saved, true, &devices),
        StartupDecision::Configured(2)
    );
    assert_eq!(
        startup_decision(true, true, 2, &saved, true, &devices),
        StartupDecision::Off
    );
}

#[test]
fn startup_decision_restores_only_a_present_saved_camera() {
    let saved = LastCamera {
        index: Some(1),
        name: Some("B".into()),
    };
    assert_eq!(
        startup_decision(
            false,
            false,
            0,
            &saved,
            true,
            &[camera(0, "A"), camera(1, "B")]
        ),
        StartupDecision::Restore(1)
    );
    assert_eq!(
        startup_decision(false, false, 0, &saved, true, &[camera(0, "A")]),
        StartupDecision::Missing
    );
    assert_eq!(
        startup_decision(
            false,
            false,
            0,
            &LastCamera {
                index: None,
                name: Some("B".into())
            },
            true,
            &[camera(0, "B"), camera(1, "B")]
        ),
        StartupDecision::Missing
    );
}

#[test]
fn startup_decision_is_off_without_camera_on_or_a_saved_choice() {
    let devices = vec![camera(0, "Cam")];
    assert_eq!(
        startup_decision(
            false,
            false,
            0,
            &LastCamera {
                index: Some(0),
                name: Some("Cam".into())
            },
            false,
            &devices
        ),
        StartupDecision::Off
    );
    assert_eq!(
        startup_decision(false, false, 0, &LastCamera::default(), true, &devices),
        StartupDecision::Off
    );
}

#[test]
fn settings_path_differs_by_os() {
    let win = super::settings_path_with("windows", None, Some(std::path::PathBuf::from("C:/exe")));
    assert_eq!(win, Some(std::path::PathBuf::from("C:/exe/settings.toml")));
    let mac =
        super::settings_path_with("macos", Some(std::path::PathBuf::from("/Users/test")), None);
    assert_eq!(
        mac,
        Some(std::path::PathBuf::from(
            "/Users/test/Library/Application Support/Argon/settings.toml"
        ))
    );
    let linux = super::settings_path_with_env(
        "linux",
        Some(std::path::PathBuf::from("/home/test")),
        None,
        None,
    );
    assert_eq!(
        linux,
        Some(std::path::PathBuf::from(
            "/home/test/.config/argon/settings.toml"
        ))
    );
    let linux_xdg = super::settings_path_with_env(
        "linux",
        Some(std::path::PathBuf::from("/home/test")),
        None,
        Some(std::path::PathBuf::from("/tmp/xdg")),
    );
    assert_eq!(
        linux_xdg,
        Some(std::path::PathBuf::from("/tmp/xdg/argon/settings.toml"))
    );
}

#[test]
fn migration_copies_once_and_does_not_overwrite() {
    let dir = Temp::new();
    let old = dir.0.join("old/settings.toml");
    let new = dir.0.join("new/settings.toml");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "version = 1\n").unwrap();
    assert!(super::migrate_settings_if_needed(&old, &new).unwrap());
    assert!(new.is_file());
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "version = 1\n");
    std::fs::write(&new, "version = 1\ndebug = true\n").unwrap();
    assert!(!super::migrate_settings_if_needed(&old, &new).unwrap());
    assert_eq!(
        std::fs::read_to_string(&new).unwrap(),
        "version = 1\ndebug = true\n"
    );
    let missing_old = dir.0.join("nope.toml");
    let target = dir.0.join("target.toml");
    assert!(!super::migrate_settings_if_needed(&missing_old, &target).unwrap());
    assert!(!target.exists());
}

#[test]
fn migration_survives_unreadable_old_location() {
    let dir = Temp::new();
    let old = dir.0.join("readonly/settings.toml");
    let new = dir.0.join("new/settings.toml");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "version = 1\n").unwrap();
    let _ = super::migrate_settings_if_needed(&old, &new);
    let _ = load(&new);
}

#[test]
fn windows_settings_path_stays_beside_executable() {
    let path = super::settings_path_with(
        "windows",
        Some(std::path::PathBuf::from("/home/test")),
        Some(std::path::PathBuf::from("/opt/argon")),
    );
    assert_eq!(
        path,
        Some(std::path::PathBuf::from("/opt/argon/settings.toml"))
    );
}
