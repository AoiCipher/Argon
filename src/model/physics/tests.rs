use super::*;
use ayagami_render::ParamInfo;

fn host_for(bundle: &ModelBundle) -> ParamHost {
    let mut ids = bundle.physics3.input_ids.clone();
    ids.extend(bundle.physics3.output_ids.iter().cloned());
    ids.push("ParamAngleX".into());
    ids.push("ParamEyeLOpen".into());
    ids.push("ParamBreath".into());
    ids.sort();
    ids.dedup();
    let params = ids
        .into_iter()
        .enumerate()
        .map(|(uid, id)| ParamInfo {
            uid: uid as u32,
            id,
            min: -100.0,
            max: 100.0,
            default: 0.0,
        })
        .collect();
    ParamHost::new(params)
}

#[test]
#[ignore = "needs ARGON_TEST_MODEL_DEVELOPER set to a Live2D character folder"]
fn developer_physics_bridge_resolves_and_applies() {
    let model3 = crate::test_support::developer_model_path();
    let stem = model3
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".model3.json"))
        .expect("developer model is a .model3.json file");
    let moc3 = model3.with_file_name(format!("{stem}.moc3"));
    let bundle = ModelBundle::load(&model3);
    let mut file = std::fs::File::open(&moc3).expect("moc3 exists beside the model3 file");
    let model = ParsedModel::load(&mut file).expect("valid moc3");

    let mut host = host_for(&bundle);
    let mut bridge =
        PhysicsBridge::new(&model, host.registry(), &bundle, &host).expect("physics enabled");
    assert!(bridge.warnings().is_empty(), "{:?}", bridge.warnings());
    assert!(bridge.input_key_count() > 0);
    assert!(bridge.output_key_count() > 0);
    assert!(bridge.rotation_boost().is_finite());

    let mut driver = Driver::new(&model);
    let angle = host.registry().uid_of("ParamAngleX").expect("ParamAngleX");
    host.set_base(angle, 12.0);
    host.begin_frame();
    host.set_scratch(angle, 30.0);
    bridge.apply(&mut host, &mut driver, 0.1);

    assert_eq!(host.base(angle), 12.0, "base is untouched");
    for meta in host.registry().iter() {
        assert!(
            host.get(meta.uid).is_finite(),
            "{} became non-finite",
            meta.id
        );
        assert_eq!(
            host.base(meta.uid),
            if meta.uid == angle { 12.0 } else { 0.0 }
        );
    }
    assert!(!bridge.output_uids().is_empty());
}
