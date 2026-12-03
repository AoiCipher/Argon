use std::path::{Path, PathBuf};

pub(crate) mod scan;
pub(crate) mod select;

/// One place to look, with the label printed in the startup log.
struct Candidate {
    path: PathBuf,
    label: &'static str,
}

/// Why a path cannot be an asset root. `None` means it can.
fn root_rejection(path: &Path) -> Option<String> {
    if !path.join("character").is_dir() {
        return Some("missing character/".into());
    }
    if !path.join("model").is_dir() {
        return Some("missing model/".into());
    }
    None
}

/// Resolve the root once from the executable's own directory. Never from the
/// working directory, and never by walking up from it.
pub(crate) fn root(override_path: Option<&str>) -> std::io::Result<Option<PathBuf>> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(PathBuf::from));
    let mut candidates = Vec::new();
    if let Some(dir) = &exe_dir {
        candidates.push(Candidate {
            path: dir.join("assets"),
            label: "exe-dir",
        });
    }
    if let Some(path) = override_path {
        candidates.push(Candidate {
            path: PathBuf::from(path),
            label: "character.assets_root",
        });
    }
    if let Some(dir) = &exe_dir {
        candidates.push(Candidate {
            path: dir.join("../Resources/assets"),
            label: "macos-bundle",
        });
    }
    #[cfg(debug_assertions)]
    candidates.push(Candidate {
        path: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"),
        label: "dev-manifest",
    });

    for candidate in &candidates {
        match root_rejection(&candidate.path) {
            None => {
                crate::diag!(
                    "asset: root path={} source={} reason=has character/ and model/",
                    candidate.path.display(),
                    candidate.label
                );
                return Ok(Some(candidate.path.clone()));
            }
            Some(reason) => crate::diag!(
                "asset: root candidate rejected path={} source={} reason={reason}",
                candidate.path.display(),
                candidate.label
            ),
        }
    }
    let tried: Vec<String> = candidates
        .iter()
        .map(|candidate| candidate.path.display().to_string())
        .collect();
    crate::diag!(
        "asset: root no asset root found; tried {} path(s): {}",
        tried.len(),
        tried.join(", ")
    );
    let Some(exe_dir) = exe_dir.as_deref() else {
        return Ok(None);
    };
    let path = create_default_root(exe_dir)?;
    crate::diag!("asset: root created path={} source=exe-dir", path.display());
    Ok(Some(path))
}

fn create_default_root(exe_dir: &Path) -> std::io::Result<PathBuf> {
    let path = exe_dir.join("assets");
    std::fs::create_dir_all(path.join("character"))?;
    std::fs::create_dir_all(path.join("model"))?;
    Ok(path)
}

#[cfg(test)]
mod tests;
