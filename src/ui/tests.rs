use super::state::{
    AppSnapshot, ExpressionRow, ExpressionSnapshot, ModelInfo, ModelSnapshot, RuntimeInfo, Tab,
};
use super::tests_support::{draw_body, draw_body_metrics, draw_body_with, frame};

#[test]
fn popup_has_no_header_row_and_shows_camera_controls() {
    let (state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    let all_text = draw_body(&state, &status, &devices, &runtime, 800.0);
    for expected in [
        "Camera",
        "Model",
        "Model settings",
        "App settings",
        "Device: USB Camera (index 0)",
        "State: Stopped",
        "Delivery: —",
        "Rescan",
        "Start camera",
        "Preview",
        "Start camera automatically when Argon opens",
    ] {
        assert!(
            all_text.contains(expected),
            "label {expected:?} missing from frame. Text was:\n{all_text}"
        );
    }
    assert!(
        !all_text.contains("Camera on"),
        "old switch remains: {all_text}"
    );
    assert!(!all_text.contains("✕"), "close box remains: {all_text}");
    assert!(!all_text.contains("Available when tracking"));
}

#[test]
fn preview_warning_is_drawn_until_it_is_answered() {
    let (mut state, status, devices) = frame();
    state.preview_warning = true;
    let text = draw_body(&state, &status, &devices, &RuntimeInfo::default(), 800.0);
    for expected in [
        "Warning: this is direct camera feed, no filter or anything!",
        "Okay",
        "Close",
    ] {
        assert!(
            text.contains(expected),
            "label {expected:?} missing: {text}"
        );
    }

    state.preview_warning = false;
    let text = draw_body(&state, &status, &devices, &RuntimeInfo::default(), 800.0);
    assert!(
        !text.contains("direct camera feed"),
        "warning must disappear once answered: {text}"
    );
}

#[test]
fn texture_size_reports_applying_and_errors() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    state.tab = Tab::AppSettings;
    let app = AppSnapshot {
        texture_applying: true,
        texture_error: Some("This GPU supports up to 4096 px.".into()),
        ..Default::default()
    };
    let text = draw_body_with(
        &state,
        &status,
        &devices,
        &runtime,
        &ModelSnapshot::default(),
        &ExpressionSnapshot::default(),
        &app,
        1600.0,
    );
    assert!(text.contains("Applying…"), "{text}");
    assert!(text.contains("This GPU supports up to 4096 px."), "{text}");
}

#[test]
fn app_settings_shows_plain_language_controls_and_advanced() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    state.tab = Tab::AppSettings;
    let app = AppSnapshot {
        landmarker_options: vec!["hiyori / hiyori.onnx".into()],
        landmarker_selected: Some(0),
        ..Default::default()
    };
    let text = draw_body_with(
        &state,
        &status,
        &devices,
        &runtime,
        &ModelSnapshot::default(),
        &ExpressionSnapshot::default(),
        &app,
        1600.0,
    );
    for expected in [
        "Face tracking",
        "Face tracking runs on",
        "Graphics card is faster. CPU works everywhere.",
        "Changes apply right away.",
        "Movement smoothing",
        "Smooths out shaky tracking. Higher means steadier, but the model reacts a little later.",
        "Blink detection",
        "Recenter",
        "Performance mode",
        "Battery saver uses less power. Smooth looks best but uses more.",
        "Warn when FPS drops below",
        "fps",
        "Max texture size",
        "Higher keeps more detail when zoomed in, but uses more GPU and memory.",
        "8192 costs more. Applies right away.",
        "Advanced",
        "Model",
        "Rescan",
        "assets/model/<name>.onnx or assets/model/<folder>/<name>.onnx",
    ] {
        assert!(
            text.contains(expected),
            "label {expected:?} missing from App settings. Text was:\n{text}"
        );
    }
    assert!(!text.contains("Not available yet"), "{text}");
    assert!(
        text.find("App settings").unwrap() < text.find("Face tracking").unwrap(),
        "tabs must stay above a tall body: {text}"
    );
}

#[test]
fn model_tabs_show_cards_and_expression_rows() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    let models = ModelSnapshot {
        items: vec![ModelInfo {
            id: "NaraXZ".into(),
            name: "Nara XZ".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let expressions = ExpressionSnapshot {
        model: "NaraXZ".into(),
        rows: vec![ExpressionRow {
            name: "Smile".into(),
            file: "joy.exp.json".into(),
            key: "Num1".into(),
            bound: true,
            active: true,
            ..Default::default()
        }],
        clear_all_key: "Ctrl+Shift+Delete".into(),
        ..Default::default()
    };
    state.tab = Tab::Model;
    let text = draw_body_with(
        &state,
        &status,
        &devices,
        &runtime,
        &models,
        &expressions,
        &AppSnapshot::default(),
        800.0,
    );
    for expected in ["Nara XZ", "○ Ready", "Render model", "Show model folder"] {
        assert!(
            text.contains(expected),
            "label {expected:?} missing from Model. Text was:\n{text}"
        );
    }
    assert!(!text.contains("C:/models"), "raw path remains: {text}");
    assert!(
        !text.contains("Models"),
        "duplicate heading remains: {text}"
    );

    state.tab = Tab::ModelSettings;
    let text = draw_body_with(
        &state,
        &status,
        &devices,
        &runtime,
        &models,
        &expressions,
        &AppSnapshot::default(),
        800.0,
    );
    for expected in [
        "NaraXZ",
        "Smile",
        "joy.exp.json",
        "Num1",
        "Try",
        "Clear all expressions",
        "Ctrl+Shift+Delete",
    ] {
        assert!(
            text.contains(expected),
            "label {expected:?} missing from Model settings. Text was:\n{text}"
        );
    }
    assert!(
        !text.contains("Clear all key:"),
        "old key label remains: {text}"
    );
    assert!(
        !text.contains("sidecar"),
        "old sidecar wording remains: {text}"
    );
    assert!(
        !text.contains("Global keys"),
        "old key hint remains: {text}"
    );
    assert!(!text.contains("Not available yet"), "{text}");
    assert!(!text.contains("Rescan"), "{text}");
    assert!(!text.contains("✕"), "close box remains: {text}");
}

#[test]
fn models_without_expressions_explain_why() {
    let (mut state, status, devices) = frame();
    state.tab = Tab::ModelSettings;
    let text = draw_body_with(
        &state,
        &status,
        &devices,
        &RuntimeInfo::default(),
        &ModelSnapshot::default(),
        &ExpressionSnapshot::default(),
        &AppSnapshot::default(),
        800.0,
    );
    assert!(
        text.contains(
            "This model doesn't have toggleable expressions, or Argon can't read them correctly."
        ),
        "missing plain-language explanation: {text}"
    );
}

#[test]
fn tall_tabs_scroll_inside_the_popup() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    state.tab = Tab::AppSettings;
    let (_, lowest) = draw_body_metrics(
        &state,
        &status,
        &devices,
        &runtime,
        &ModelSnapshot::default(),
        &ExpressionSnapshot::default(),
        &AppSnapshot::default(),
        260.0,
    );
    let limit = (260.0_f32 * 0.72_f32).max(180.0_f32);
    assert!(
        lowest <= limit + 2.0,
        "App settings drew to {lowest:.1}px inside a {limit:.1}px popup"
    );
}

#[test]
fn long_expression_list_stays_inside_the_popup() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    state.tab = Tab::ModelSettings;
    let expressions = ExpressionSnapshot {
        model: "NaraXZ".into(),
        rows: (0..40)
            .map(|position| ExpressionRow {
                name: format!("Expression {position:02}"),
                file: format!("expression_{position:02}.exp.json"),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let (_, lowest) = draw_body_metrics(
        &state,
        &status,
        &devices,
        &runtime,
        &ModelSnapshot::default(),
        &expressions,
        &AppSnapshot::default(),
        260.0,
    );
    let limit = (260.0_f32 * 0.72_f32).max(180.0_f32);
    assert!(
        lowest <= limit + 2.0,
        "Model settings drew to {lowest:.1}px inside a {limit:.1}px popup"
    );
}

#[test]
fn camera_has_one_start_control_and_an_auto_start_checkbox() {
    let (state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    let text = draw_body(&state, &status, &devices, &runtime, 800.0);
    assert!(
        text.contains("Start camera"),
        "start button missing: {text}"
    );
    assert!(
        !text.contains("Stop camera"),
        "stop button shown while stopped: {text}"
    );
    assert!(!text.contains("Camera on"), "old switch remains: {text}");
    assert!(
        text.contains("Start camera automatically when Argon opens"),
        "auto-start checkbox missing: {text}"
    );
}

#[test]
fn app_settings_groups_effects_and_display_and_confirms_reset() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    state.tab = Tab::AppSettings;
    let text = draw_body(&state, &status, &devices, &runtime, 1200.0);
    for heading in ["Face tracking", "Performance", "Effects", "Display"] {
        assert!(text.contains(heading), "heading {heading} missing: {text}");
    }
    assert!(
        text.contains("Confirm restore"),
        "reset needs a confirmation step: {text}"
    );
    assert!(
        !text.contains("Verified:"),
        "runtime label must name the real device: {text}"
    );
}

#[test]
fn expression_rows_show_their_own_key_conflicts() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    let expressions = ExpressionSnapshot {
        model: "NaraXZ".into(),
        rows: vec![
            ExpressionRow {
                name: "Smile".into(),
                file: "a.exp.json".into(),
                key: "Num1".into(),
                bound: true,
                conflict: Some("NaraXZ · Wave".into()),
                ..Default::default()
            },
            ExpressionRow {
                name: "Wave".into(),
                file: "b.exp.json".into(),
                key: "Num1".into(),
                bound: true,
                conflict: Some("NaraXZ · Smile".into()),
                ..Default::default()
            },
        ],
        clear_all_key: "Ctrl+Shift+Delete".into(),
        ..Default::default()
    };
    state.tab = Tab::ModelSettings;
    let text = draw_body_with(
        &state,
        &status,
        &devices,
        &runtime,
        &ModelSnapshot::default(),
        &expressions,
        &AppSnapshot::default(),
        800.0,
    );
    let flags = text.matches("In use").count();
    assert!(
        flags >= 2,
        "both rows with the same key must be flagged, found {flags}: {text}"
    );
}

#[test]
fn focus_only_keys_are_labelled_on_their_row() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    let expressions = ExpressionSnapshot {
        model: "NaraXZ".into(),
        rows: vec![ExpressionRow {
            name: "Smile".into(),
            file: "smile.exp.json".into(),
            key: "1 (focus only)".into(),
            bound: true,
            ..Default::default()
        }],
        clear_all_key: "F9".into(),
        ..Default::default()
    };
    state.tab = Tab::ModelSettings;
    let text = draw_body_with(
        &state,
        &status,
        &devices,
        &runtime,
        &ModelSnapshot::default(),
        &expressions,
        &AppSnapshot::default(),
        800.0,
    );
    assert!(text.contains("focus only"), "{text}");
    assert!(
        !text.contains("smile.exp.json"),
        "matching filename must stay on hover"
    );
}

#[test]
fn expression_settings_state_the_hotkey_scope() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    let expressions = ExpressionSnapshot {
        model: "NaraXZ".into(),
        rows: vec![ExpressionRow {
            name: "Smile".into(),
            file: "smile.exp.json".into(),
            key: "F1".into(),
            bound: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    state.tab = Tab::ModelSettings;
    let text = draw_body_with(
        &state,
        &status,
        &devices,
        &runtime,
        &ModelSnapshot::default(),
        &expressions,
        &AppSnapshot::default(),
        800.0,
    );
    if cfg!(windows) {
        assert!(!text.contains("Windows-only"), "{text}");
    } else {
        assert!(text.contains("Windows-only"), "{text}");
    }
}

#[test]
fn unbound_rows_and_clear_all_use_the_same_keybind_label() {
    let (mut state, status, devices) = frame();
    let runtime = RuntimeInfo::default();
    let expressions = ExpressionSnapshot {
        model: "NaraXZ".into(),
        rows: vec![ExpressionRow {
            name: "Smile".into(),
            file: "smile.exp.json".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    state.tab = Tab::ModelSettings;
    let text = draw_body_with(
        &state,
        &status,
        &devices,
        &runtime,
        &ModelSnapshot::default(),
        &expressions,
        &AppSnapshot::default(),
        800.0,
    );
    let count = text.matches("Set keybind").count();
    assert!(
        count >= 2,
        "row and clear-all keybinds need the same label: {text}"
    );
}
