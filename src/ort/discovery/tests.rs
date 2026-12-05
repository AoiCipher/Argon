use super::*;

fn temp_base(name: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "argon-discovery-{name}-{}-{unique}",
        std::process::id()
    ))
}

fn detector_model(size: u32) -> Vec<u8> {
    let anchors =
        (size as i64 / 8) * (size as i64 / 8) * 2 + (size as i64 / 16) * (size as i64 / 16) * 6;
    onnx_model(
        (
            "input",
            vec![Some(1), Some(3), Some(size as i64), Some(size as i64)],
        ),
        &[
            ("regressors", vec![Some(1), Some(anchors), Some(16)]),
            ("scores", vec![Some(1), Some(anchors)]),
        ],
    )
}

fn landmarker_model(size: u32) -> Vec<u8> {
    onnx_model(
        (
            "input",
            vec![Some(1), Some(3), Some(size as i64), Some(size as i64)],
        ),
        &[
            ("landmarks", vec![Some(1), Some(1404)]),
            ("presence", vec![Some(1)]),
        ],
    )
}

fn write_pair(dir: &Path, mesh: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("detector.onnx"), detector_model(128)).unwrap();
    std::fs::write(dir.join(mesh), landmarker_model(256)).unwrap();
}

fn valid_ids(entries: &[Entry]) -> Vec<(String, String)> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Valid {
                id, display_name, ..
            } => Some((id.clone(), display_name.clone())),
            Entry::Rejected { .. } => None,
        })
        .collect()
}

#[test]
fn scan_lists_root_and_one_level_children_sorted_by_label() {
    let root = temp_base("layout");
    write_pair(&root, "root.onnx");
    write_pair(&root.join("zeta"), "zeta.onnx");
    write_pair(&root.join("other model"), "other model.onnx");
    std::fs::create_dir_all(root.join("empty")).unwrap();
    std::fs::create_dir_all(root.join("deep/nested")).unwrap();
    std::fs::write(root.join("deep/nested/ignored.onnx"), landmarker_model(256)).unwrap();
    std::fs::write(root.join("notes.txt"), b"not a model").unwrap();

    let entries = scan(&root);
    assert_eq!(
        valid_ids(&entries),
        vec![
            (
                "other model/other model.onnx".into(),
                "other model / other model.onnx".into()
            ),
            ("root.onnx".into(), "root.onnx".into()),
            ("zeta/zeta.onnx".into(), "zeta / zeta.onnx".into()),
        ]
    );
    let rejected: Vec<_> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Rejected { path, reason } => Some((
                path.file_name().unwrap().to_string_lossy().into_owned(),
                reason.clone(),
            )),
            Entry::Valid { .. } => None,
        })
        .collect();
    assert_eq!(
        rejected,
        vec![
            ("deep".into(), "no .onnx files".into()),
            ("empty".into(), "no .onnx files".into()),
        ]
    );
    assert_eq!(
        entries[0],
        Entry::Valid {
            id: "other model/other model.onnx".into(),
            display_name: "other model / other model.onnx".into(),
            path: root.join("other model/other model.onnx"),
        }
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn scan_keeps_duplicate_file_names_distinct_by_folder() {
    let root = temp_base("duplicate");
    write_pair(&root, "other model.onnx");
    write_pair(&root.join("other model"), "other model.onnx");

    let entries = scan(&root);
    assert_eq!(
        valid_ids(&entries),
        vec![
            (
                "other model/other model.onnx".into(),
                "other model / other model.onnx".into()
            ),
            ("other model.onnx".into(), "other model.onnx".into()),
        ]
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn scan_ignores_deep_files_and_non_onnx_files() {
    let root = temp_base("depth");
    std::fs::create_dir_all(root.join("two/deep")).unwrap();
    std::fs::write(root.join("two/deep/model.onnx"), landmarker_model(256)).unwrap();
    std::fs::write(root.join("two/detector.onnx"), detector_model(128)).unwrap();
    std::fs::write(root.join("two/readme.onnx"), b"not onnx").unwrap();
    std::fs::write(root.join("two/notes.txt"), b"not a model").unwrap();

    let entries = scan(&root);
    assert!(valid_ids(&entries).is_empty());
    assert!(
        entries
            .iter()
            .all(|entry| matches!(entry, Entry::Rejected { .. }))
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn scan_empty_root_has_no_entries() {
    let root = temp_base("empty-root");
    std::fs::create_dir_all(&root).unwrap();
    assert!(scan(&root).is_empty());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn verify_file_pairs_the_selected_landmarker_with_its_own_detector() {
    let root = temp_base("verify");
    write_pair(&root.join("first"), "first.onnx");
    write_pair(&root.join("second"), "second.onnx");

    let env = super::super::backend::environment().unwrap();
    let files = verify_file(env, &root.join("second/second.onnx")).unwrap();
    assert_eq!(files.detect_path, root.join("second/detector.onnx"));
    assert_eq!(files.mesh_path, root.join("second/second.onnx"));
    assert_eq!(files.detect_size, (128, 128));
    assert_eq!(files.mesh_size, (256, 256));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn verify_file_rejects_a_detector_or_a_landmarker_without_a_detector() {
    let root = temp_base("verify-reject");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("detector.onnx"), detector_model(128)).unwrap();

    let env = super::super::backend::environment().unwrap();
    let error = verify_file(env, &root.join("detector.onnx")).err().unwrap();
    assert!(error.contains("is a detector, not a landmarker"), "{error}");

    std::fs::write(root.join("mesh.onnx"), landmarker_model(256)).unwrap();
    std::fs::remove_file(root.join("detector.onnx")).unwrap();
    let error = verify_file(env, &root.join("mesh.onnx")).err().unwrap();
    assert!(error.contains("no detector model in folder"), "{error}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn relative_ids_use_forward_slashes_on_every_platform() {
    assert_eq!(relative_id(None, "a.onnx"), "a.onnx");
    assert_eq!(
        relative_id(Some("other model"), "a.onnx"),
        "other model/a.onnx"
    );
    assert_eq!(relative_label(None, "a.onnx"), "a.onnx");
    assert_eq!(
        relative_label(Some("other model"), "a.onnx"),
        "other model / a.onnx"
    );
}

// Minimal ONNX protobuf writer: enough for ort to load metadata without inference.
fn varint(mut value: u64, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn field_int(tag: u8, value: i64, out: &mut Vec<u8>) {
    out.push(tag);
    varint(value as u64, out);
}

fn field_bytes(tag: u8, value: &[u8], out: &mut Vec<u8>) {
    out.push(tag);
    varint(value.len() as u64, out);
    out.extend_from_slice(value);
}

fn field_str(tag: u8, value: &str, out: &mut Vec<u8>) {
    field_bytes(tag, value.as_bytes(), out);
}

fn value_info(name: &str, dims: &[Option<i64>]) -> Vec<u8> {
    let mut shape = Vec::new();
    for dim in dims {
        let mut dimension = Vec::new();
        match dim {
            Some(value) => field_int(0x08, *value, &mut dimension),
            None => field_str(0x12, "N", &mut dimension),
        }
        field_bytes(0x0a, &dimension, &mut shape);
    }
    let mut tensor = Vec::new();
    field_int(0x08, 1, &mut tensor);
    field_bytes(0x12, &shape, &mut tensor);
    let mut ty = Vec::new();
    field_bytes(0x0a, &tensor, &mut ty);
    let mut info = Vec::new();
    field_str(0x0a, name, &mut info);
    field_bytes(0x12, &ty, &mut info);
    info
}

fn constant_node(name: &str, output: &str, dims: &[i64]) -> Vec<u8> {
    let mut tensor = Vec::new();
    for dim in dims {
        field_int(0x08, *dim, &mut tensor);
    }
    field_int(0x10, 1, &mut tensor);
    field_str(0x42, name, &mut tensor);
    let elements: usize = dims.iter().map(|dim| *dim as usize).product();
    field_bytes(0x4a, &vec![0u8; elements * 4], &mut tensor);
    let mut attribute = Vec::new();
    field_str(0x0a, "value", &mut attribute);
    field_bytes(0x2a, &tensor, &mut attribute);
    attribute.extend_from_slice(&[0xa0, 0x01]);
    varint(4, &mut attribute);
    let mut node = Vec::new();
    field_str(0x12, output, &mut node);
    field_str(0x1a, name, &mut node);
    field_str(0x22, "Constant", &mut node);
    field_bytes(0x2a, &attribute, &mut node);
    node
}

fn onnx_model(input: (&str, Vec<Option<i64>>), outputs: &[(&str, Vec<Option<i64>>)]) -> Vec<u8> {
    let mut graph = Vec::new();
    for (index, (name, symbolic)) in outputs.iter().enumerate() {
        let concrete: Vec<i64> = symbolic.iter().map(|dim| dim.unwrap_or(1)).collect();
        field_bytes(
            0x0a,
            &constant_node(&format!("n{index}"), name, &concrete),
            &mut graph,
        );
    }
    field_str(0x12, "g", &mut graph);
    field_bytes(0x5a, &value_info(input.0, &input.1), &mut graph);
    for (name, dims) in outputs {
        field_bytes(0x62, &value_info(name, dims), &mut graph);
    }
    let mut model = Vec::new();
    field_int(0x08, 8, &mut model);
    field_str(0x12, "argon-strictness-test", &mut model);
    field_bytes(0x3a, &graph, &mut model);
    let mut opset = Vec::new();
    field_int(0x10, 13, &mut opset);
    field_bytes(0x42, &opset, &mut model);
    model
}

fn classify_bytes(bytes: &[u8], name: &str, dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let env = super::super::backend::environment().unwrap();
    let session = ort::session::Session::builder(env)
        .unwrap()
        .commit_from_file(&path)
        .unwrap();
    super::classify(&session).err().unwrap()
}

#[test]
fn rejects_a_valid_onnx_with_the_wrong_input_rank() {
    let base = temp_base("rank");
    let bytes = onnx_model(
        ("input", vec![Some(1), Some(3), Some(4)]),
        &[("output", vec![Some(1), Some(3), Some(4)])],
    );
    let reason = classify_bytes(&bytes, "rank.onnx", &base);
    eprintln!("wrong input rank rejected: {reason}");
    assert!(
        reason.contains("is not NCHW with 3 channels"),
        "unexpected reason: {reason}"
    );
    std::fs::remove_dir_all(&base).ok();
}

#[test]
fn rejects_a_detector_with_a_mismatched_anchor_count() {
    let base = temp_base("anchors");
    let bytes = onnx_model(
        ("input", vec![Some(1), Some(3), Some(128), Some(128)]),
        &[
            ("regressors", vec![Some(1), Some(16), Some(896)]),
            ("scores", vec![Some(1), Some(100)]),
        ],
    );
    let reason = classify_bytes(&bytes, "anchors.onnx", &base);
    eprintln!("anchor count mismatch rejected: {reason}");
    assert!(
        reason.contains("match neither"),
        "unexpected reason: {reason}"
    );
    assert!(reason.contains("[1, 100]"), "unexpected reason: {reason}");
    std::fs::remove_dir_all(&base).ok();
}
