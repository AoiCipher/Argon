use super::*;

fn valid(id: &str) -> Entry {
    Entry::Valid {
        id: id.into(),
        display_name: id.into(),
        path: PathBuf::from(id),
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_ids(
    characters: &[Entry],
    landmarkers: &[Entry],
    configured_character: Option<&str>,
    configured_model: Option<&str>,
    configured_landmarker: Option<&str>,
    model_path: Option<&str>,
    saved_character: Option<&str>,
    saved_landmarker: Option<&str>,
) -> (AssetSelection, Vec<String>) {
    let mut warnings = Vec::new();
    let selection = resolve(
        characters,
        landmarkers,
        configured_character,
        configured_model,
        configured_landmarker,
        model_path,
        saved_character,
        saved_landmarker,
        &mut warnings,
    );
    (selection, warnings)
}

#[test]
fn configured_id_wins_over_saved_and_default() {
    let (selection, warnings) = resolve_ids(
        &[valid("alpha"), valid("beta")],
        &[valid("mediapipe/a.onnx"), valid("other/b.onnx")],
        Some("beta"),
        Some("other/b.onnx"),
        None,
        None,
        Some("alpha"),
        Some("mediapipe/a.onnx"),
    );
    assert_eq!(selection.character_id.as_deref(), Some("beta"));
    assert_eq!(selection.landmarker_id.as_deref(), Some("other/b.onnx"));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn first_valid_model_is_the_default() {
    let (selection, _) = resolve_ids(
        &[],
        &[valid("mediapipe/a.onnx"), valid("other/b.onnx")],
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert_eq!(selection.landmarker_id.as_deref(), Some("mediapipe/a.onnx"));

    let (selection, _) = resolve_ids(
        &[],
        &[valid("else/c.onnx")],
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert_eq!(selection.landmarker_id.as_deref(), Some("else/c.onnx"));
}

#[test]
fn fallback_is_flagged_but_explicit_and_saved_are_not() {
    let (fallback, _) = resolve_ids(
        &[],
        &[valid("mediapipe/a.onnx")],
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert!(fallback.landmarker_is_default);

    let (explicit, _) = resolve_ids(
        &[],
        &[valid("mediapipe/a.onnx"), valid("other/b.onnx")],
        None,
        Some("other/b.onnx"),
        None,
        None,
        None,
        None,
    );
    assert!(!explicit.landmarker_is_default);

    let (saved, _) = resolve_ids(
        &[],
        &[valid("mediapipe/a.onnx")],
        None,
        None,
        None,
        None,
        None,
        Some("mediapipe/a.onnx"),
    );
    assert!(!saved.landmarker_is_default);
}

#[test]
fn legacy_folder_setting_still_selects_a_model() {
    let (selection, warnings) = resolve_ids(
        &[],
        &[valid("mediapipe/a.onnx")],
        None,
        None,
        Some("mediapipe/a.onnx"),
        None,
        None,
        None,
    );
    assert_eq!(selection.landmarker_id.as_deref(), Some("mediapipe/a.onnx"));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn invalid_configured_id_falls_back_to_saved() {
    let (selection, warnings) = resolve_ids(
        &[valid("alpha")],
        &[valid("mediapipe/a.onnx")],
        Some("missing"),
        Some("missing"),
        None,
        None,
        Some("alpha"),
        Some("mediapipe/a.onnx"),
    );
    assert_eq!(selection.character_id.as_deref(), Some("alpha"));
    assert_eq!(selection.landmarker_id.as_deref(), Some("mediapipe/a.onnx"));
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("character.id"));
    assert!(warnings[1].contains("model"));
}

#[test]
fn stale_saved_ids_are_flagged_and_cleared() {
    let (selection, warnings) = resolve_ids(
        &[valid("alpha")],
        &[valid("mediapipe/a.onnx")],
        None,
        None,
        None,
        None,
        Some("gone"),
        Some("gone"),
    );
    assert!(selection.stale_character && selection.stale_landmarker);
    assert_eq!(selection.character_id, None);
    assert_eq!(selection.landmarker_id.as_deref(), Some("mediapipe/a.onnx"));
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("last_character"));
    assert!(warnings[1].contains("last_landmarker"));
}

#[test]
fn explicit_model_path_does_not_overwrite_saved_character() {
    let (selection, warnings) = resolve_ids(
        &[valid("alpha")],
        &[valid("mediapipe/a.onnx")],
        Some("alpha"),
        None,
        None,
        Some("C:\\models\\explicit.model3.json"),
        Some("beta"),
        Some("mediapipe/a.onnx"),
    );
    assert_eq!(selection.character_id, None);
    assert_eq!(selection.character_path, None);
    assert!(selection.stale_character);
    assert!(warnings.iter().any(|w| w.contains("last_character")));
}

#[test]
fn empty_model_list_has_no_selection() {
    let (selection, warnings) = resolve_ids(&[], &[], None, None, None, None, None, None);
    assert_eq!(selection.landmarker_id, None);
    assert!(!selection.stale_landmarker);
    assert!(warnings.is_empty(), "{warnings:?}");
}
