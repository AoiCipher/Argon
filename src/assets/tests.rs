use super::root_rejection;
use std::path::PathBuf;

fn temp_base(name: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "argon-assets-{name}-{}-{unique}",
        std::process::id()
    ))
}

#[test]
fn root_needs_both_subdirectories() {
    let base = temp_base("root");
    std::fs::create_dir_all(base.join("character")).unwrap();
    assert_eq!(root_rejection(&base).as_deref(), Some("missing model/"));
    std::fs::create_dir_all(base.join("model")).unwrap();
    assert_eq!(root_rejection(&base), None);
    std::fs::remove_dir_all(&base).ok();
}

#[test]
fn a_missing_root_reports_both_subdirectories() {
    assert_eq!(
        root_rejection(&temp_base("absent")).as_deref(),
        Some("missing character/")
    );
}

#[test]
fn default_root_creates_character_and_model_directories() {
    let exe_dir = temp_base("default-root");
    let root = super::create_default_root(&exe_dir).unwrap();
    assert!(root.join("character").is_dir());
    assert!(root.join("model").is_dir());
    std::fs::remove_dir_all(&exe_dir).unwrap();
}

#[test]
fn default_root_reports_creation_errors() {
    let exe_dir = temp_base("default-root-error");
    let character = exe_dir.join("assets/character");
    std::fs::create_dir_all(&exe_dir).unwrap();
    std::fs::create_dir_all(character.parent().unwrap()).unwrap();
    std::fs::write(&character, "").unwrap();
    assert!(super::create_default_root(&exe_dir).is_err());
    std::fs::remove_dir_all(&exe_dir).unwrap();
}
