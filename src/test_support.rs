//! Helpers for tests that need real, licensed files from a developer's machine.
//! They stay ignored by default and fail loudly when the matching variable is
//! missing, so a clean checkout never reports a false pass.

use std::path::PathBuf;

/// Folder for `ARGON_TEST_MODEL_DEVELOPER`, resolved to its `.model3.json`.
pub(crate) fn developer_model_path() -> PathBuf {
    dotenvy::dotenv().ok();
    std::env::var_os("ARGON_TEST_MODEL_DEVELOPER")
        .map(PathBuf::from)
        .and_then(|folder| crate::model::find_model3(&folder))
        .unwrap_or_else(|| {
            panic!(
                "set ARGON_TEST_MODEL_DEVELOPER to a Live2D character folder (see .env.example)"
            )
        })
}

/// Folder for `ARGON_TEST_LANDMARKER_DEVELOPER`, holding the ONNX pair.
pub(crate) fn developer_landmarker_dir() -> PathBuf {
    dotenvy::dotenv().ok();
    match std::env::var_os("ARGON_TEST_LANDMARKER_DEVELOPER").map(PathBuf::from) {
        Some(folder) if folder.is_dir() => folder,
        _ => panic!(
            "set ARGON_TEST_LANDMARKER_DEVELOPER to an ONNX landmarker folder (see .env.example)"
        ),
    }
}
