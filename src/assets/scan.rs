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
mod tests {
    use super::*;

    fn temp_base(name: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("argon-scan-{name}-{}-{unique}", std::process::id()))
    }

    #[test]
    fn child_folders_skips_files_hidden_entries_and_missing_roots() {
        let base = temp_base("children");
        std::fs::create_dir_all(base.join("zeta")).unwrap();
        std::fs::create_dir_all(base.join("Alpha")).unwrap();
        std::fs::create_dir_all(base.join(".hidden")).unwrap();
        std::fs::write(base.join("loose.txt"), b"").unwrap();
        assert_eq!(
            child_folders(&base),
            vec![
                Ok(("Alpha".into(), base.join("Alpha"))),
                Ok(("zeta".into(), base.join("zeta"))),
            ]
        );
        assert!(child_folders(&base.join("absent")).is_empty());
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    #[cfg(windows)]
    fn non_utf8_folder_is_rejected_with_a_reason() {
        use std::os::windows::ffi::OsStringExt;

        let base = temp_base("nonutf8");
        std::fs::create_dir_all(&base).unwrap();
        // An unpaired surrogate is a valid Windows filename but invalid UTF-8.
        let name = std::ffi::OsString::from_wide(&[0xD800]);
        let path = base.join(&name);
        std::fs::create_dir(&path).unwrap();
        let entries = child_folders(&base);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0], Err((path, "non-UTF-8 folder name".to_string())));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn character_picture_uses_the_first_image_file() {
        let base = temp_base("pictures");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("cover.png"), b"").unwrap();
        std::fs::write(base.join("icon.png"), b"").unwrap();
        assert_eq!(find_picture(&base), Some(base.join("cover.png")));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn character_picture_ignores_unsupported_and_nested_images() {
        let base = temp_base("first-image");
        std::fs::create_dir_all(base.join("renders")).unwrap();
        std::fs::write(base.join("zeta.jpg"), b"").unwrap();
        std::fs::write(base.join("alpha.webp"), b"").unwrap();
        std::fs::write(base.join("notes.txt"), b"").unwrap();
        std::fs::write(base.join("renders/cover.png"), b"").unwrap();
        assert_eq!(find_picture(&base), Some(base.join("zeta.jpg")));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn character_picture_accepts_jpeg() {
        let base = temp_base("jpeg");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("portrait.jpeg"), b"").unwrap();
        assert_eq!(find_picture(&base), Some(base.join("portrait.jpeg")));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn thumbnail_never_falls_back_to_model_textures() {
        let base = temp_base("thumbnail");
        let dir = base.join("cheetah");
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        let marker = dir.join("cheetah.model3.json");
        std::fs::write(
            &marker,
            r#"{"FileReferences":{"Textures":["textures/texture_00.png"]}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("textures/texture_00.png"), b"").unwrap();
        assert_eq!(find_thumbnail(&marker), None);
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn character_scan_accepts_one_marker_and_rejects_bad_ones() {
        let base = temp_base("characters");
        std::fs::create_dir_all(base.join("corrupt")).unwrap();
        std::fs::write(base.join("corrupt/corrupt.model3.json"), b"not json").unwrap();
        std::fs::create_dir_all(base.join("empty")).unwrap();
        std::fs::create_dir_all(base.join("many")).unwrap();
        std::fs::write(base.join("many/a.model3.json"), b"{}").unwrap();
        std::fs::write(base.join("many/b.model3.json"), b"{}").unwrap();
        std::fs::create_dir_all(base.join("named-after-model")).unwrap();
        std::fs::write(base.join("named-after-model/hiyori.model3.json"), b"{}").unwrap();

        let entries = scan_characters(&base);
        assert_eq!(entries.len(), 4);

        let Entry::Rejected { reason, .. } = &entries[0] else {
            panic!("corrupt marker must be rejected");
        };
        assert!(
            reason.contains("invalid model JSON"),
            "unexpected reason: {reason}"
        );

        let Entry::Rejected { reason, .. } = &entries[1] else {
            panic!("empty folder must be rejected");
        };
        assert_eq!(reason, "no .model3.json marker");

        let Entry::Rejected { reason, .. } = &entries[2] else {
            panic!("two markers must be rejected");
        };
        assert_eq!(reason, "expected one .model3.json marker, found 2");

        assert_eq!(
            entries[3],
            Entry::Valid {
                id: "named-after-model".into(),
                display_name: "named-after-model".into(),
                path: base.join("named-after-model/hiyori.model3.json"),
            }
        );
        std::fs::remove_dir_all(&base).ok();
    }
}
