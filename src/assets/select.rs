use std::collections::HashSet;
use std::path::PathBuf;

use super::scan::Entry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AssetSelection {
    pub character_id: Option<String>,
    pub character_path: Option<PathBuf>,
    pub landmarker_id: Option<String>,
    /// True when the landmarker came from the fallback, so it is not persisted.
    pub landmarker_is_default: bool,
    pub stale_character: bool,
    pub stale_landmarker: bool,
}

pub(crate) fn log_entries(kind: &str, entries: &[Entry]) {
    for entry in entries {
        match entry {
            Entry::Valid { id, path, .. } => {
                crate::diag!("asset: {kind} valid id={id} path={}", path.display());
            }
            Entry::Rejected { path, reason } => {
                crate::diag!(
                    "asset: {kind} rejected path={} reason={reason}",
                    path.display()
                );
            }
        }
    }
}

fn valid_ids(entries: &[Entry]) -> HashSet<&str> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Valid { id, .. } => Some(id.as_str()),
            Entry::Rejected { .. } => None,
        })
        .collect()
}

fn path_for(entries: &[Entry], id: &str) -> Option<PathBuf> {
    entries.iter().find_map(|entry| match entry {
        Entry::Valid {
            id: found, path, ..
        } if found == id => Some(path.clone()),
        _ => None,
    })
}

fn stale_saved(
    saved: Option<&str>,
    valid: &HashSet<&str>,
    saved_key: &str,
    warnings: &mut Vec<String>,
) -> bool {
    let Some(id) = saved else {
        return false;
    };
    if valid.contains(id) {
        return false;
    }
    warnings.push(format!(
        "saved {saved_key}=\"{id}\" is no longer available; clearing it"
    ));
    true
}

fn choose_id(
    configured_key: &str,
    configured: Option<&str>,
    saved_key: &str,
    saved: Option<&str>,
    default: Option<&str>,
    valid: &HashSet<&str>,
    warnings: &mut Vec<String>,
) -> (Option<String>, bool, bool) {
    let stale = stale_saved(saved, valid, saved_key, warnings);
    if let Some(id) = configured {
        if valid.contains(id) {
            return (Some(id.to_string()), stale, false);
        }
        warnings.push(format!(
            "{configured_key}=\"{id}\" is not an available id; ignoring it"
        ));
    }
    if let Some(id) = saved
        && valid.contains(id)
    {
        return (Some(id.to_string()), stale, false);
    }
    (
        default.filter(|id| valid.contains(id)).map(str::to_string),
        stale,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve(
    characters: &[Entry],
    landmarkers: &[Entry],
    configured_character: Option<&str>,
    configured_model: Option<&str>,
    configured_landmarker: Option<&str>,
    model_path: Option<&str>,
    saved_character: Option<&str>,
    saved_landmarker: Option<&str>,
    warnings: &mut Vec<String>,
) -> AssetSelection {
    let character_ids = valid_ids(characters);
    let landmarker_ids = valid_ids(landmarkers);
    let (character_id, stale_character, _) = choose_id(
        "character.id",
        if model_path.is_some() {
            None
        } else {
            configured_character
        },
        "last_character",
        saved_character,
        None,
        &character_ids,
        warnings,
    );
    // The first valid entry is the default, so discovery order is the default
    // order. The legacy `character.landmarker_id` is accepted as a fallback.
    let default_landmarker = landmarkers.iter().find_map(|entry| match entry {
        Entry::Valid { id, .. } => Some(id.as_str()),
        Entry::Rejected { .. } => None,
    });
    let (landmarker_id, stale_landmarker, landmarker_is_default) = choose_id(
        "model",
        configured_model.or(configured_landmarker),
        "last_landmarker",
        saved_landmarker,
        default_landmarker,
        &landmarker_ids,
        warnings,
    );
    AssetSelection {
        character_path: character_id
            .as_deref()
            .and_then(|id| path_for(characters, id)),
        character_id,
        landmarker_id,
        landmarker_is_default,
        stale_character,
        stale_landmarker,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(id: &str) -> Entry {
        Entry::Valid {
            id: id.into(),
            display_name: id.into(),
            path: PathBuf::from(id),
        }
    }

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
}
