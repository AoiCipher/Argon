use std::path::{Path, PathBuf};

/// One discovered asset, or why a candidate folder was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Entry {
    Valid {
        id: String,
        display_name: String,
        path: PathBuf,
    },
    Rejected {
        path: PathBuf,
        reason: String,
    },
}

/// A child folder with a UTF-8 name, or its path and the reason it was rejected.
pub(crate) type ChildFolder = Result<(String, PathBuf), (PathBuf, String)>;

/// Immediate, non-hidden child folders of `root`, sorted by name. A missing or
/// unreadable root is an empty scan, never an error.
pub(crate) fn child_folders(root: &Path) -> Vec<ChildFolder> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            folders.push(Err((path, "non-UTF-8 folder name".into())));
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        folders.push(Ok((name, path)));
    }
    folders.sort_by(|left, right| folder_path(left).cmp(folder_path(right)));
    folders
}

fn folder_path(folder: &ChildFolder) -> &Path {
    match folder {
        Ok((_, path)) => path,
        Err((path, _)) => path,
    }
}

/// Marker files end in this suffix; the base name is whatever the model uses.
pub(crate) const CHARACTER_MARKER_SUFFIX: &str = ".model3.json";

/// Card pictures live beside the marker. The first image file in the folder
/// wins so no config entry is needed.
const PICTURE_EXTENSIONS: [&str; 3] = ["png", "jpg", "jpeg"];

fn is_picture(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                PICTURE_EXTENSIONS
                    .iter()
                    .any(|wanted| extension.eq_ignore_ascii_case(wanted))
            })
}

pub(crate) fn find_picture(dir: &Path) -> Option<PathBuf> {
    let mut pictures: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_picture(path))
        .collect();
    if pictures.is_empty() {
        return None;
    }
    pictures.sort();
    pictures.into_iter().next()
}

/// Card pictures only come from the character folder itself: no textures,
/// nested renders, or generated placeholders.
pub(crate) fn find_thumbnail(marker: &Path) -> Option<PathBuf> {
    find_picture(marker.parent()?)
}

/// A character folder is valid when it holds exactly one readable JSON marker.
/// Real models name the marker after the model, not the folder, so the marker
/// name is not required to match the id.
pub(crate) fn scan_characters(root: &Path) -> Vec<Entry> {
    child_folders(root)
        .into_iter()
        .map(|child| {
            let (id, dir) = match child {
                Ok(folder) => folder,
                Err((path, reason)) => return Entry::Rejected { path, reason },
            };
            let markers: Vec<PathBuf> = match std::fs::read_dir(&dir) {
                Ok(entries) => entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| {
                        path.is_file()
                            && path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .is_some_and(|name| name.ends_with(CHARACTER_MARKER_SUFFIX))
                    })
                    .collect(),
                Err(error) => {
                    return Entry::Rejected {
                        path: dir,
                        reason: format!("cannot read character folder: {error}"),
                    };
                }
            };
            let reason = match markers.len() {
                0 => Some(format!("no {CHARACTER_MARKER_SUFFIX} marker")),
                1 => match std::fs::read_to_string(&markers[0]) {
                    Err(error) => Some(format!("cannot read marker: {error}")),
                    Ok(text) => serde_json::from_str::<serde_json::Value>(&text)
                        .err()
                        .map(|error| format!("invalid model JSON: {error}")),
                },
                count => Some(format!(
                    "expected one {CHARACTER_MARKER_SUFFIX} marker, found {count}"
                )),
            };
            match reason {
                None => Entry::Valid {
                    id: id.clone(),
                    display_name: id,
                    path: markers.into_iter().next().unwrap(),
                },
                Some(reason) => Entry::Rejected { path: dir, reason },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
