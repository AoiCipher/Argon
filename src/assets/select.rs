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
mod tests;
