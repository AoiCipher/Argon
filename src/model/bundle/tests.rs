use super::*;

#[test]
fn hiyori_bundle_has_expected_inventory() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/character/hiyori_vts/hiyori.model3.json");
    let bundle = ModelBundle::load(&path);
    assert_eq!(bundle.parameters.len(), 21);
    assert_eq!(bundle.mappings().len(), 21);
    assert_eq!(bundle.input_names.len(), 12);
    assert_eq!(bundle.hotkeys.len(), 3);
    assert_eq!(bundle.physics3.setting_count, 11);
    assert_eq!(bundle.physics3.output_ids.len(), 35);
    assert_eq!(bundle.motions.len(), 10);
    assert_eq!(bundle.motion_keyed_params.len(), 34);
    assert!(
        bundle
            .motion_keyed_params
            .iter()
            .any(|id| id == "ParamBreath")
    );
    assert!(bundle.groups.iter().any(|group| group.name == "EyeBlink"));
    assert!(bundle.groups.iter().any(|group| group.name == "LipSync"));
    assert!(bundle.physics.use_legacy);
    assert!(bundle.warnings.is_empty(), "{:?}", bundle.warnings);
}

#[test]
fn cheetah_infers_body_angles_and_enables_physics() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/character/cheetah/vtuber cheetah  2.model3.json");
    let mut bundle = ModelBundle::load(&path);
    bundle.infer_body = true;
    assert!(!bundle.has_sidecar);
    assert!(bundle.physics.use_physics);
    assert!(!bundle.display.groups.is_empty());
    let mappings = bundle.mappings();
    for id in ["ParamBodyAngleX", "ParamBodyAngleY", "ParamBodyAngleZ"] {
        assert!(
            mappings.iter().any(|mapping| mapping.output == id),
            "missing inferred mapping for {id}"
        );
    }
    assert!(
        !mappings
            .iter()
            .any(|mapping| mapping.output == "Param11" || mapping.output == "Param12"),
        "physics-owned parameters must stay untouched"
    );
}

#[test]
fn sidecar_mappings_never_gain_inferred_rows() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/character/NaraXZ/NaraXZ.model3.json");
    let bundle = ModelBundle::load(&path);
    assert!(bundle.has_sidecar);
    assert_eq!(bundle.mappings().len(), bundle.parameters.len());
}

#[test]
fn expressions_and_pose_are_read_from_file_references() {
    let dir = std::env::temp_dir().join("argon-bundle-file-references");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("exp.model3.json");
    std::fs::write(
            &path,
            r#"{"Version":3,"FileReferences":{"Moc":"x.moc3","Textures":[],"Pose":"pose.motion3.json","Expressions":[{"Name":"happy","File":"happy.exp3.json"},"sad.exp3.json"]}}"#,
        )
        .expect("write fixture");
    std::fs::write(
        dir.join("happy.exp3.json"),
        r#"{"Parameters":[{"Id":"ParamMouthForm","Value":1.0,"Blend":"Add"}]}"#,
    )
    .expect("write expression");
    std::fs::write(dir.join("sad.exp3.json"), r#"{"Parameters":[]}"#).expect("write expression");
    std::fs::write(dir.join("surprise.exp3.json"), r#"{"Parameters":[]}"#)
        .expect("write loose expression");
    std::fs::write(
        dir.join("pose.motion3.json"),
        r#"{"Curves":[{"Target":"Parameter","Id":"ParamBodyAngleZ"}]}"#,
    )
    .expect("write pose");

    let bundle = ModelBundle::load(&path);
    assert_eq!(bundle.expressions.len(), 3);
    assert_eq!(bundle.expressions[0].name, "happy");
    assert_eq!(bundle.expressions[0].file, "happy.exp3.json");
    assert_eq!(bundle.expressions[0].params.len(), 1);
    assert_eq!(bundle.expressions[0].params[0].id, "ParamMouthForm");
    assert_eq!(bundle.expressions[0].params[0].blend, "Add");
    assert_eq!(bundle.expressions[1].name, "sad");
    assert_eq!(bundle.expressions[2].name, "surprise");
    assert_eq!(bundle.pose.as_deref(), Some("pose.motion3.json"));
    assert_eq!(bundle.pose_keyed_params, ["ParamBodyAngleZ"]);
    assert!(bundle.warnings.is_empty(), "{:?}", bundle.warnings);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_sidecars_are_empty_not_fatal() {
    let dir = std::env::temp_dir().join("argon-bundle-missing-sidecars");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("empty.model3.json");
    std::fs::write(
        &path,
        r#"{"Version":3,"FileReferences":{"Moc":"x.moc3","Textures":[]}}"#,
    )
    .expect("write fixture");
    let bundle = ModelBundle::load(&path);
    assert!(bundle.parameters.is_empty());
    assert_eq!(bundle.mappings().len(), 12);
    assert!(bundle.motions.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sidecar_aliases_and_empty_input_are_kept() {
    assert_eq!(normalize_input("Brows").as_deref(), Some("Brows"));
    assert_eq!(normalize_input("EyeLeftX").as_deref(), Some("EyeRightX"));
    assert_eq!(normalize_input("EyeLeftY").as_deref(), Some("EyeRightY"));
    assert_eq!(normalize_input("").as_deref(), Some(""));

    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/character/NaraXZ/NaraXZ.model3.json");
    let bundle = ModelBundle::load(&path);
    assert!(
        bundle
            .parameters
            .iter()
            .any(|mapping| mapping.input == "Brows")
    );
    assert!(
        bundle
            .parameters
            .iter()
            .any(|mapping| mapping.input.is_empty() && mapping.use_breathing)
    );
    assert!(bundle.input_names.iter().any(|name| name == "Brows"));
    assert!(!bundle.input_names.iter().any(|name| name.is_empty()));
}
