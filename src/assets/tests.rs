use super::root_rejection;

#[test]
fn root_needs_both_subdirectories() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    std::fs::create_dir_all(base.join("character")).unwrap();
    assert_eq!(root_rejection(base).as_deref(), Some("missing model/"));
    std::fs::create_dir_all(base.join("model")).unwrap();
    assert_eq!(root_rejection(base), None);
}

#[test]
fn a_missing_root_reports_both_subdirectories() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        root_rejection(dir.path()).as_deref(),
        Some("missing character/")
    );
}

#[test]
fn default_root_creates_character_and_model_directories() {
    let dir = tempfile::tempdir().unwrap();
    let root = super::create_default_root(dir.path()).unwrap();
    assert!(root.join("character").is_dir());
    assert!(root.join("model").is_dir());
}

#[test]
fn default_root_reports_creation_errors() {
    let dir = tempfile::tempdir().unwrap();
    let character = dir.path().join("assets/character");
    std::fs::create_dir_all(character.parent().unwrap()).unwrap();
    std::fs::write(&character, "").unwrap();
    assert!(super::create_default_root(dir.path()).is_err());
}
