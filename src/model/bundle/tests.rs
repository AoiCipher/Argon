use super::*;
use std::path::Path;

fn write_sidecar(dir: &Path, vtube: &str) {
    std::fs::write(
        dir.join("sample.model3.json"),
        r#"{"Version":3,"FileReferences":{"Moc":"x.moc3","Textures":[]}}"#,
    )
    .unwrap();
    std::fs::write(dir.join("sample.vtube.json"), vtube).unwrap();
}

#[test]
fn sidecar_mappings_never_gain_inferred_rows() {
    let temp = tempfile::tempdir().unwrap();
    write_sidecar(
        temp.path(),
        r#"{
            "ParameterSettings": [
                {"Input":"Brows","OutputLive2D":"ParamBrowLY"},
                {"Input":"","OutputLive2D":"ParamBreath","UseBreathing":true}
            ],
            "PhysicsSettings": {"Use": true}
        }"#,
    );
    let bundle = ModelBundle::load(&temp.path().join("sample.model3.json"));
    assert!(bundle.has_sidecar);
    assert_eq!(bundle.mappings().len(), bundle.parameters.len());
}

#[test]
fn infers_body_angles_and_enables_physics() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    std::fs::write(
        dir.join("sample.model3.json"),
        r#"{"Version":3,"FileReferences":{"Moc":"x.moc3","Textures":[],"Physics":"sample.physics3.json","DisplayInfo":"sample.cdi3.json"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("sample.cdi3.json"),
        r#"{"ParameterGroups":[{"Id":"Body","Name":"Body"}],"Parameters":[{"Id":"ParamBodyAngleX","GroupId":"Body"},{"Id":"ParamBodyAngleY","GroupId":"Body"},{"Id":"ParamBodyAngleZ","GroupId":"Body"}]}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("sample.physics3.json"),
        r#"{"PhysicsSettings":[{"Input":[{"Source":{"Id":"ParamAngleX"}}],"Output":[{"Destination":{"Id":"Param11"}}]}]}"#,
    )
    .unwrap();
    let mut bundle = ModelBundle::load(&dir.join("sample.model3.json"));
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
fn expressions_and_pose_are_read_from_file_references() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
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
}

#[test]
fn missing_sidecars_are_empty_not_fatal() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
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
}

#[test]
fn sidecar_aliases_and_empty_input_are_kept() {
    assert_eq!(normalize_input("Brows").as_deref(), Some("Brows"));
    assert_eq!(normalize_input("EyeLeftX").as_deref(), Some("EyeRightX"));
    assert_eq!(normalize_input("EyeLeftY").as_deref(), Some("EyeRightY"));
    assert_eq!(normalize_input("").as_deref(), Some(""));

    let temp = tempfile::tempdir().unwrap();
    write_sidecar(
        temp.path(),
        r#"{
            "ParameterSettings": [
                {"Input":"Brows","OutputLive2D":"ParamBrowLY"},
                {"Input":"","OutputLive2D":"ParamBreath","UseBreathing":true}
            ]
        }"#,
    );
    let bundle = ModelBundle::load(&temp.path().join("sample.model3.json"));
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

#[test]
#[ignore = "needs ARGON_TEST_MODEL_DEVELOPER set to a Live2D character folder"]
fn developer_bundle_loads_without_warnings() {
    let path = crate::test_support::developer_model_path();
    let bundle = ModelBundle::load(&path);
    assert!(bundle.warnings.is_empty(), "{:?}", bundle.warnings);
    assert!(!bundle.mappings().is_empty());
    if bundle.has_sidecar {
        assert_eq!(bundle.mappings().len(), bundle.parameters.len());
    }
}
