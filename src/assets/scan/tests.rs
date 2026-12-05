use super::*;

#[test]
fn child_folders_skips_files_hidden_entries_and_missing_roots() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    std::fs::create_dir_all(base.join("zeta")).unwrap();
    std::fs::create_dir_all(base.join("Alpha")).unwrap();
    std::fs::create_dir_all(base.join(".hidden")).unwrap();
    std::fs::write(base.join("loose.txt"), b"").unwrap();
    assert_eq!(
        child_folders(base),
        vec![
            Ok(("Alpha".into(), base.join("Alpha"))),
            Ok(("zeta".into(), base.join("zeta"))),
        ]
    );
    assert!(child_folders(&base.join("absent")).is_empty());
}

#[test]
#[cfg(windows)]
fn non_utf8_folder_is_rejected_with_a_reason() {
    use std::os::windows::ffi::OsStringExt;

    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    // An unpaired surrogate is a valid Windows filename but invalid UTF-8.
    let name = std::ffi::OsString::from_wide(&[0xD800]);
    let path = base.join(&name);
    std::fs::create_dir(&path).unwrap();
    let entries = child_folders(base);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0], Err((path, "non-UTF-8 folder name".to_string())));
}

#[test]
fn character_picture_uses_the_first_image_file() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    std::fs::write(base.join("cover.png"), b"").unwrap();
    std::fs::write(base.join("icon.png"), b"").unwrap();
    assert_eq!(find_picture(base), Some(base.join("cover.png")));
}

#[test]
fn character_picture_ignores_unsupported_and_nested_images() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    std::fs::create_dir_all(base.join("renders")).unwrap();
    std::fs::write(base.join("zeta.jpg"), b"").unwrap();
    std::fs::write(base.join("alpha.webp"), b"").unwrap();
    std::fs::write(base.join("notes.txt"), b"").unwrap();
    std::fs::write(base.join("renders/cover.png"), b"").unwrap();
    assert_eq!(find_picture(base), Some(base.join("zeta.jpg")));
}

#[test]
fn character_picture_accepts_jpeg() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    std::fs::write(base.join("portrait.jpeg"), b"").unwrap();
    assert_eq!(find_picture(base), Some(base.join("portrait.jpeg")));
}

#[test]
fn thumbnail_never_falls_back_to_model_textures() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("sample-a");
    std::fs::create_dir_all(base.join("textures")).unwrap();
    let marker = base.join("sample-a.model3.json");
    std::fs::write(
        &marker,
        r#"{"FileReferences":{"Textures":["textures/texture_00.png"]}}"#,
    )
    .unwrap();
    std::fs::write(base.join("textures/texture_00.png"), b"").unwrap();
    assert_eq!(find_thumbnail(&marker), None);
}

#[test]
fn character_scan_accepts_one_marker_and_rejects_bad_ones() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    std::fs::create_dir_all(base.join("corrupt")).unwrap();
    std::fs::write(base.join("corrupt/corrupt.model3.json"), b"not json").unwrap();
    std::fs::create_dir_all(base.join("empty")).unwrap();
    std::fs::create_dir_all(base.join("many")).unwrap();
    std::fs::write(base.join("many/a.model3.json"), b"{}").unwrap();
    std::fs::write(base.join("many/b.model3.json"), b"{}").unwrap();
    std::fs::create_dir_all(base.join("named-after-model")).unwrap();
    std::fs::write(base.join("named-after-model/sample-b.model3.json"), b"{}").unwrap();

    let entries = scan_characters(base);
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
            path: base.join("named-after-model/sample-b.model3.json"),
        }
    );
}
