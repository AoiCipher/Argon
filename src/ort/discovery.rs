use std::path::{Path, PathBuf};

use ort::environment::Environment;
use ort::session::Session;
use ort::value::{TensorElementType, ValueType};

use super::model_files::input_hw;
use crate::assets::scan::{self, Entry};

/// The two model files and their discovered input sizes for one valid folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandmarkerFiles {
    pub detect_path: PathBuf,
    pub mesh_path: PathBuf,
    pub detect_size: (u32, u32),
    pub mesh_size: (u32, u32),
}

/// One verified selection. The camera setup closure reads it on every Start,
/// so it takes effect on the next Start and never swaps a live session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandmarkerChoice {
    pub id: String,
    pub files: LandmarkerFiles,
}

enum Kind {
    Detector,
    Landmarker,
}

fn output_shapes(session: &Session) -> Vec<Option<Vec<i64>>> {
    session
        .outputs()
        .iter()
        .map(|output| match output.dtype() {
            ValueType::Tensor { ty, shape, .. } if *ty == TensorElementType::Float32 => {
                Some(shape.iter().copied().collect())
            }
            _ => None,
        })
        .collect()
}

/// Identifies a model by output contract, not filename, so any matching pair
/// works. Anchor count follows the detector's own input size.
fn classify(session: &Session) -> Result<(Kind, (u32, u32)), String> {
    let size = input_hw(session)?;
    let (width, height) = size;
    let outputs = output_shapes(session);
    // ONNX reports dynamic batch as -1; each run feeds exactly one image.
    let single_batch = |shape: &[i64]| shape.first().is_some_and(|dim| *dim == 1 || *dim == -1);

    if outputs.len() == 2 {
        if let (Some(regressors), Some(scores)) = (&outputs[0], &outputs[1]) {
            let expected = (width as i64 / 8) * (height as i64 / 8) * 2
                + (width as i64 / 16) * (height as i64 / 16) * 6;
            // Some exports keep a trailing singleton on the score tensor.
            if regressors.len() == 3
                && single_batch(regressors)
                && regressors[2] == 16
                && regressors[1] == expected
                && single_batch(scores)
                && match scores.len() {
                    2 => scores[1] == expected,
                    3 => scores[1] == expected && scores[2] == 1,
                    _ => false,
                }
            {
                return Ok((Kind::Detector, size));
            }
        }
        // The mesh export may keep K points separate instead of flattened.
        if let (Some(landmarks), Some(presence)) = (&outputs[0], &outputs[1])
            && single_batch(landmarks)
            && landmarks[1] > 0
            && match landmarks.len() {
                2 => landmarks[1] % 3 == 0,
                3 => landmarks[2] == 3,
                _ => false,
            }
            && !presence.is_empty()
            && presence.iter().all(|dim| *dim == 1 || *dim == -1)
        {
            return Ok((Kind::Landmarker, size));
        }
    }

    let summary: Vec<String> = outputs
        .iter()
        .map(|shape| match shape {
            Some(shape) => format!("{shape:?}"),
            None => "non-tensor".into(),
        })
        .collect();
    Err(format!(
        "outputs [{}] match neither [1,A,16]/[1,A] detector nor [1,K*3]/[1] landmarker",
        summary.join(", ")
    ))
}

fn is_onnx(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
}

/// Immediate `.onnx` files in `dir`, sorted by path. A missing or unreadable
/// folder is an error, not an empty list.
fn onnx_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir).map_err(|error| format!("cannot read folder: {error}"))?;
    let mut models: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_onnx(path))
        .collect();
    models.sort();
    Ok(models)
}

fn classify_path(env: &Environment, path: &Path) -> Result<(Kind, (u32, u32)), String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let session = Session::builder(env)
        .map_err(|error| format!("{name}: cannot build session: {error}"))?
        .commit_from_file(path)
        .map_err(|error| format!("{name}: cannot load model: {error}"))?;
    let result = classify(&session);
    crate::diag!(
        "model: {} -> {}",
        path.display(),
        match &result {
            Ok((kind, _size)) => format!(
                "ok ({})",
                match kind {
                    Kind::Detector => "detector",
                    Kind::Landmarker => "landmarker",
                }
            ),
            Err(reason) => format!("unusable: {reason}"),
        }
    );
    result.map_err(|error| format!("{name}: {error}"))
}

/// The first detector in `dir`, ignoring `skip`. Files that do not classify are
/// not detectors and are skipped.
fn find_detector(env: &Environment, dir: &Path, skip: &Path) -> Option<(PathBuf, (u32, u32))> {
    for path in onnx_files(dir).ok()? {
        if path == skip {
            continue;
        }
        if let Ok((Kind::Detector, size)) = classify_path(env, &path) {
            return Some((path, size));
        }
    }
    None
}

/// Resolve one selected landmarker `.onnx` file and its detector. No inference
/// runs and no camera is opened; the caller owns the process Environment.
pub(crate) fn verify_file(env: &Environment, path: &Path) -> Result<LandmarkerFiles, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let (kind, mesh_size) = classify_path(env, path)?;
    if !matches!(kind, Kind::Landmarker) {
        return Err(format!("{name}: is a detector, not a landmarker"));
    }
    let dir = path
        .parent()
        .ok_or_else(|| format!("{name}: no parent folder"))?;
    let (detect_path, detect_size) = find_detector(env, dir, path)
        .ok_or_else(|| format!("{name}: no detector model in folder"))?;
    Ok(LandmarkerFiles {
        detect_path,
        mesh_path: path.to_path_buf(),
        detect_size,
        mesh_size,
    })
}

/// Resolve a selected `.onnx` path using the same metadata check as the scan.
pub(crate) fn verify_selected(path: &Path) -> Result<LandmarkerFiles, String> {
    let env = super::backend::environment()?;
    verify_file(env, path)
}

fn relative_id(folder: Option<&str>, file_name: &str) -> String {
    match folder {
        Some(folder) => format!("{folder}/{file_name}"),
        None => file_name.to_owned(),
    }
}

fn relative_label(folder: Option<&str>, file_name: &str) -> String {
    match folder {
        Some(folder) => format!("{folder} / {file_name}"),
        None => file_name.to_owned(),
    }
}

/// Every landmarker `.onnx` directly under `dir` becomes one entry. Browsers
/// show `folder / file.onnx` while the persisted id stays `folder/file.onnx`.
fn scan_dir(env: &Environment, dir: &Path, folder: Option<&str>) -> Vec<Entry> {
    let models = match onnx_files(dir) {
        Ok(models) => models,
        Err(reason) => {
            crate::diag!("model: {reason}");
            return vec![Entry::Rejected {
                path: dir.to_path_buf(),
                reason,
            }];
        }
    };
    if models.is_empty() {
        return match folder {
            Some(_) => {
                crate::diag!("model: no .onnx files in {}", dir.display());
                vec![Entry::Rejected {
                    path: dir.to_path_buf(),
                    reason: "no .onnx files".into(),
                }]
            }
            None => Vec::new(),
        };
    }
    crate::diag!("model: {} .onnx file(s) in {}", models.len(), dir.display());

    let mut has_detector = false;
    let mut meshes = Vec::new();
    let mut entries = Vec::new();
    for path in models {
        match classify_path(env, &path) {
            Ok((Kind::Detector, _)) => has_detector = true,
            Ok((Kind::Landmarker, _)) => meshes.push(path),
            Err(reason) => entries.push(Entry::Rejected { path, reason }),
        }
    }

    if meshes.is_empty() {
        if has_detector {
            entries.push(Entry::Rejected {
                path: dir.to_path_buf(),
                reason: "no landmarker model in folder".into(),
            });
        }
        return entries;
    }
    if !has_detector {
        for path in meshes {
            entries.push(Entry::Rejected {
                path,
                reason: "no detector model in folder".into(),
            });
        }
        return entries;
    }

    for path in meshes {
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            entries.push(Entry::Rejected {
                path,
                reason: "non-UTF-8 model name".into(),
            });
            continue;
        };
        entries.push(Entry::Valid {
            id: relative_id(folder, file_name),
            display_name: relative_label(folder, file_name),
            path,
        });
    }
    entries
}

fn entry_sort_key(entry: &Entry) -> (u8, String) {
    match entry {
        Entry::Valid { display_name, .. } => (0, display_name.to_lowercase()),
        Entry::Rejected { path, .. } => (1, path.to_string_lossy().to_lowercase()),
    }
}

/// Every landmarker `.onnx` one level under `root` is an entry: root files and
/// files in immediate child folders. Deeper files and non-`.onnx` files are
/// ignored. Each landmarker pairs with the first detector in its own folder.
pub(crate) fn scan(root: &Path) -> Vec<Entry> {
    crate::diag!("model: scanning {}", root.display());
    let children = scan::child_folders(root);
    let env = match super::backend::environment() {
        Ok(env) => env,
        Err(error) => {
            crate::diag!("model: ONNX runtime unavailable: {error}");
            return children
                .into_iter()
                .map(|child| match child {
                    Err((path, reason)) => Entry::Rejected { path, reason },
                    Ok((_, path)) => Entry::Rejected {
                        path,
                        reason: format!("ONNX runtime unavailable: {error}"),
                    },
                })
                .collect();
        }
    };
    let mut entries = scan_dir(env, root, None);
    for child in children {
        match child {
            Err((path, reason)) => {
                crate::diag!("model: folder {}: rejected ({reason})", path.display());
                entries.push(Entry::Rejected { path, reason });
            }
            Ok((name, path)) => {
                let dir_entries = scan_dir(env, &path, Some(&name));
                for entry in &dir_entries {
                    match entry {
                        Entry::Valid { id, .. } => {
                            crate::diag!("model: found landmarker '{id}'");
                        }
                        Entry::Rejected { path, reason } => {
                            crate::diag!("model: rejected {}: {reason}", path.display());
                        }
                    }
                }
                entries.extend(dir_entries);
            }
        }
    }
    entries.sort_by_key(entry_sort_key);
    crate::diag!(
        "model: {} landmarker(s) available",
        entries
            .iter()
            .filter(|entry| matches!(entry, Entry::Valid { .. }))
            .count()
    );
    entries
}

#[cfg(test)]
pub(crate) fn fixture_files() -> Option<LandmarkerFiles> {
    let root = crate::assets::root(None).ok()??.join("model");
    let path = scan(&root).into_iter().find_map(|entry| match entry {
        Entry::Valid { path, .. } => Some(path),
        Entry::Rejected { .. } => None,
    })?;
    let env = super::backend::environment().ok()?;
    verify_file(env, &path).ok()
}

#[cfg(test)]
mod tests;
