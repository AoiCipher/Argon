use super::texture::{downscale_to_cap, halve_rgba};
use super::{find_model3, inspect_model};

#[test]
fn inspect_finds_model3_in_a_folder() {
    let temp = tempfile::tempdir().unwrap();
    let marker = temp.path().join("sample.model3.json");
    std::fs::write(&marker, "{}").unwrap();
    let found = find_model3(temp.path()).expect("folder has a model3 marker");
    assert_eq!(found, marker);
    assert_eq!(find_model3(&found), Some(found));
}

#[test]
#[ignore = "needs ARGON_TEST_MODEL_DEVELOPER set to a Live2D character folder"]
fn developer_inspect_model_succeeds() {
    let path = crate::test_support::developer_model_path();
    let folder = path.parent().expect("model3 lives in a folder");
    inspect_model(folder).expect("inspection is headless and succeeds");
}

#[test]
fn inspect_handles_spaces_and_missing_sidecars() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("argon inspect スペース folder");
    std::fs::create_dir_all(&dir).unwrap();
    let model3 = dir.join("empty.model3.json");
    std::fs::write(
        &model3,
        r#"{"Version":3,"FileReferences":{"Moc":"x.moc3","Textures":[]}}"#,
    )
    .expect("write fixture");
    assert_eq!(find_model3(&dir), Some(model3.clone()));

    let no_marker = dir.join("nested");
    let _ = std::fs::create_dir_all(&no_marker);
    assert_eq!(find_model3(&no_marker), None);

    inspect_model(&dir).expect("missing sidecars still exit ok");
    inspect_model(&no_marker).expect("folder without a marker still exits ok");
}

#[test]
fn downscale_caps_dimension_and_averages() {
    // 4x4 per-pixel checkerboard: every 2x2 block averages to half red/green.
    let mut rgba = Vec::with_capacity(64);
    for y in 0..4 {
        for x in 0..4 {
            let red = (x + y) % 2 == 0;
            rgba.extend_from_slice(if red {
                &[255, 0, 0, 255]
            } else {
                &[0, 255, 0, 255]
            });
        }
    }
    let (out, width, height) = downscale_to_cap(&rgba, 4, 4, 2).expect("should downscale");
    assert_eq!((width, height), (2, 2));
    assert_eq!(out.len(), 16);
    for pixel in out.as_chunks::<4>().0 {
        assert_eq!(pixel, &[127, 127, 0, 255], "every pixel is the average");
    }
}

#[test]
fn downscale_skips_small_textures() {
    let rgba = vec![0u8; 64 * 64 * 4];
    assert!(downscale_to_cap(&rgba, 64, 64, 2048).is_none());
}

#[test]
fn zero_cap_stops_at_one_pixel() {
    let rgba = vec![7; 2 * 4 * 4];
    let (out, width, height) = downscale_to_cap(&rgba, 2, 4, 0).unwrap();
    assert_eq!((width, height), (1, 1));
    assert_eq!(out, vec![7; 4]);
    assert!(downscale_to_cap(&out, 1, 1, 0).is_none());
}

#[test]
fn halve_handles_odd_dimensions() {
    let rgba = vec![7u8; 3 * 5 * 4];
    let (out, width, height) = halve_rgba(&rgba, 3, 5);
    assert_eq!((width, height), (1, 2));
    assert_eq!(out.len(), 8);
    assert!(out.iter().all(|&byte| byte == 7));
}
