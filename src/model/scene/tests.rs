use super::*;
use ayagami_render::ParamInfo;

#[test]
fn background_shaders_parse_and_validate() {
    for (label, source) in [("rgba", BG_SHADER), ("yuv", VIDEO_BG_SHADER)] {
        let module = wgpu::naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|error| panic!("{label} shader does not parse: {error:?}"));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|error| panic!("{label} shader is invalid: {error:?}"));
    }
}

fn test_host() -> ParamHost {
    ParamHost::new(vec![
        ParamInfo {
            uid: 9,
            id: "Param9".into(),
            min: -1.0,
            max: 1.0,
            default: 0.0,
        },
        ParamInfo {
            uid: 25,
            id: "Param25".into(),
            min: -1.0,
            max: 2.0,
            default: 0.0,
        },
    ])
}

fn apply(host: &mut ParamHost, params: Vec<(u32, f32, String)>) {
    host.begin_frame();
    for (uid, value, blend) in params {
        let meta = host.registry().get(uid).unwrap().clone();
        let value = expression_value(host.get(uid), value, &blend, meta.min, meta.max).unwrap();
        host.set_scratch(uid, value);
    }
}

#[test]
fn expression_add_multiply_and_overwrite_stay_finite_and_in_range() {
    let added = expression_value(0.4, 0.3, "Add", 0.0, 1.0).unwrap();
    assert!((added - 0.7).abs() < 1e-6, "got {added}");
    assert_eq!(expression_value(0.4, 2.0, "Add", 0.0, 1.0), Some(1.0));
    assert_eq!(expression_value(0.4, 0.5, "Multiply", 0.0, 1.0), Some(0.2));
    assert_eq!(
        expression_value(0.4, -2.0, "Overwrite", -1.0, 1.0),
        Some(-1.0)
    );
    assert_eq!(expression_value(f32::NAN, 0.5, "Add", 0.0, 1.0), None);
}

#[test]
fn two_active_expressions_keep_parameters_from_both_files() {
    let mut expressions = BTreeMap::new();
    expressions.insert("bj3.exp3.json".into(), vec![(25, 1.0, "Add".into())]);
    expressions.insert("angry.exp3.json".into(), vec![(9, 1.0, "Add".into())]);
    let mut active = Vec::new();
    toggle_expression(&mut active, "bj3.exp3.json");
    toggle_expression(&mut active, "angry.exp3.json");
    assert_eq!(active, ["bj3.exp3.json", "angry.exp3.json"]);

    let mut host = test_host();
    apply(&mut host, expression_params(&expressions, &active));
    assert_eq!(host.get(25), 1.0);
    assert_eq!(host.get(9), 1.0);

    toggle_expression(&mut active, "bj3.exp3.json");
    assert_eq!(active, ["angry.exp3.json"]);
    apply(&mut host, expression_params(&expressions, &active));
    assert_eq!(host.get(25), 0.0);
    assert_eq!(host.get(9), 1.0);
}

#[test]
#[ignore = "requires a headless wgpu adapter"]
fn background_shader_compiles() {
    let ctx = pollster::block_on(GpuContext::new(None, &[])).unwrap();
    let errors = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let _ = ctx
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("argon.bg.shader.test"),
            source: wgpu::ShaderSource::Wgsl(BG_SHADER.into()),
        });
    assert!(pollster::block_on(errors.pop()).is_none());
}

#[test]
fn clearing_all_expressions_restores_default_parameters() {
    let mut expressions = BTreeMap::new();
    expressions.insert("bj3.exp3.json".into(), vec![(25, 1.0, "Add".into())]);
    expressions.insert("angry.exp3.json".into(), vec![(9, 1.0, "Add".into())]);
    let mut active = vec!["bj3.exp3.json".into(), "angry.exp3.json".into()];

    let mut host = test_host();
    apply(&mut host, expression_params(&expressions, &active));
    assert_eq!(host.get(25), 1.0);
    assert_eq!(host.get(9), 1.0);

    active.clear();
    apply(&mut host, expression_params(&expressions, &active));
    assert_eq!(host.get(25), 0.0);
    assert_eq!(host.get(9), 0.0);
}

#[test]
fn two_active_expressions_layer_the_same_parameter() {
    let mut expressions = BTreeMap::new();
    expressions.insert("bj3.exp3.json".into(), vec![(25, 1.0, "Add".into())]);
    expressions.insert("angry.exp3.json".into(), vec![(25, 0.5, "Multiply".into())]);
    let mut active = Vec::new();
    toggle_expression(&mut active, "bj3.exp3.json");
    toggle_expression(&mut active, "angry.exp3.json");

    let mut host = test_host();
    apply(&mut host, expression_params(&expressions, &active));
    assert_eq!(host.get(25), 0.5);

    toggle_expression(&mut active, "angry.exp3.json");
    assert_eq!(active, ["bj3.exp3.json"]);
    apply(&mut host, expression_params(&expressions, &active));
    assert_eq!(host.get(25), 1.0);
}
