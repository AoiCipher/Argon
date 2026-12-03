use super::*;
use ayagami_render::ParamInfo;

fn hiyori_bundle() -> Option<ModelBundle> {
    crate::model::character_asset("hiyori_vts/hiyori.model3.json")
        .map(|path| ModelBundle::load(&path))
}

fn hiyori_model() -> Option<ParsedModel> {
    let path = crate::model::character_asset("hiyori_vts/hiyori.moc3")?;
    let mut file = std::fs::File::open(path).expect("moc3 exists");
    Some(ParsedModel::load(&mut file).expect("valid moc3"))
}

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
fn cross_check_resolves_all_physics_ids() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let Some(model) = hiyori_model() else {
        return;
    };
    let host = host_for(&bundle);
    let bridge =
        PhysicsBridge::new(&model, host.registry(), &bundle, &host).expect("physics enabled");
    assert!(bridge.warnings().is_empty(), "{:?}", bridge.warnings());
    assert_eq!(bridge.input_key_count(), 5);
    assert_eq!(bridge.output_key_count(), 35);
    assert_eq!(bridge.rotation_boost(), 0.2);
}

#[test]
fn apply_keeps_scratch_finite_and_never_writes_base() {
    let Some(bundle) = hiyori_bundle() else {
        return;
    };
    let Some(model) = hiyori_model() else {
        return;
    };
    let mut host = host_for(&bundle);
    let mut bridge =
        PhysicsBridge::new(&model, host.registry(), &bundle, &host).expect("physics enabled");
    let mut driver = Driver::new(&model);

    let angle = host.registry().uid_of("ParamAngleX").unwrap();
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
    assert!(
        bridge
            .output_uids()
            .contains(&host.registry().uid_of("ParamHairFront").unwrap())
    );
}
