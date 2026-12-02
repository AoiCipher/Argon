use super::*;

#[test]
fn anchors_match_blazeface_layout() {
    let anchors = generate_anchors((128, 128));
    assert_eq!(anchors.len(), 896);
    assert_eq!(anchors[0], [0.5 / 16.0, 0.5 / 16.0]); // first stride-8 cell
    assert_eq!(anchors[511], [15.5 / 16.0, 15.5 / 16.0]); // last stride-8 cell
    assert_eq!(anchors[512], [0.5 / 8.0, 0.5 / 8.0]); // first stride-16 cell
    assert_eq!(anchors[895], [7.5 / 8.0, 7.5 / 8.0]);
}

#[test]
fn anchors_follow_the_detector_input_size() {
    let anchors = generate_anchors((64, 64));
    assert_eq!(anchors.len(), (8 * 8) * 2 + (4 * 4) * 6);
    assert_eq!(anchors[0], [0.5 / 8.0, 0.5 / 8.0]);
}

#[test]
fn warp_identity_samples_rgb() {
    // 2x1 image: left pixel red, right pixel green; identity mapping.
    let rgba = [255, 0, 0, 255, 0, 255, 0, 255];
    let mut dst = vec![0.0f32; 6];
    warp_affine(
        &rgba,
        &Warp {
            src: (2, 1),
            m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            dst: (2, 1),
            scale: 1.0,
            offset: 0.0,
        },
        &mut dst,
    );
    // CHW stores each color plane contiguously, not interleaved per pixel.
    assert!((dst[0] - 255.0).abs() < 0.01 && dst[1].abs() < 0.01); // left red
    assert!((dst[3] - 255.0).abs() < 0.01 && dst[2].abs() < 0.01); // right green
}

#[test]
fn warp_scales_coordinates() {
    // 2x2 checkerboard sampled into 1x1: average of all four pixels.
    let rgba = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 0, 255,
    ];
    let mut dst = vec![0.0f32; 3];
    // Sampling at (0.5, 0.5) averages all four source pixels.
    warp_affine(
        &rgba,
        &Warp {
            src: (2, 2),
            m: [2.0, 0.0, 0.5, 0.0, 2.0, 0.5],
            dst: (1, 1),
            scale: 1.0,
            offset: 0.0,
        },
        &mut dst,
    );
    assert!((dst[0] - 127.5).abs() < 0.01);
    assert!((dst[1] - 127.5).abs() < 0.01);
    // Blue exists in only one corner of the checkerboard: 255/4.
    assert!((dst[2] - 63.75).abs() < 0.01);
}

// Optional fixture: tests/fixtures/cc0-face.jpg (CC0; see tests/fixtures/README).
#[test]
fn mediapipe_end_to_end_face() {
    let fixture = std::path::Path::new("tests/fixtures/cc0-face.jpg");
    if !super::super::model_files::fixture_present(fixture) {
        return;
    }
    let jpeg = std::fs::read(fixture).unwrap();
    let rgba = nokhwa::utils::mjpeg_to_rgb(&jpeg, true).unwrap();
    let (w, h) = (960u32, 960u32);
    assert_eq!(rgba.len(), (w * h * 4) as usize, "decode size");

    let files = match super::super::discovery::fixture_files() {
        Some(files) => files,
        None => return,
    };
    let detect = files.detect_path.to_string_lossy();
    let mesh = files.mesh_path.to_string_lossy();
    let env = super::super::backend::environment().unwrap();
    let mut lm = Landmarker::new(
        env,
        &detect,
        &mesh,
        Vec::<ort::ep::ExecutionProviderDispatch>::new(),
    )
    .unwrap();
    let pts = lm.run(&rgba, w, h).expect("fixture must produce a face");

    for p in &pts {
        assert!(
            (0.0..=1.0).contains(&p[0]) && (0.0..=1.0).contains(&p[1]),
            "landmark out of frame: {p:?}"
        );
    }
    // MediaPipe canonical indices: 33/263 eye corners, 1 nose tip,
    // 61/291 mouth corners, 152 chin.
    let (eye_l, eye_r, nose, mouth_l, mouth_r, chin) =
        (pts[33], pts[263], pts[1], pts[61], pts[291], pts[152]);
    println!("eyes {eye_l:?} {eye_r:?}");
    assert!(
        (eye_l[0] - eye_r[0]).abs() > 0.08,
        "eye corners should be horizontally apart"
    );
    assert!(
        (eye_l[1] - eye_r[1]).abs() < 0.15,
        "eyes should be roughly level"
    );
    assert!(nose[1] > eye_l[1].min(eye_r[1]), "nose below eyes");
    assert!(chin[1] > nose[1], "chin below nose");
    assert!(
        (mouth_l[0] - mouth_r[0]).abs() > 0.04,
        "mouth corners apart"
    );
}

// Software dots isolate inference coordinates from window-render mapping errors.
// Run with: cargo test dbg_live_camera -- --nocapture --ignored
#[ignore]
#[test]
fn dbg_live_camera() {
    let env = super::super::backend::environment().unwrap();
    let gpus = crate::gpu::detect();
    let files =
        super::super::discovery::fixture_files().expect("no valid landmarker in asset root");
    let detect = files.detect_path.to_string_lossy();
    let mesh = files.mesh_path.to_string_lossy();
    let (lm, ep) = super::super::ep::create_landmarker(
        env,
        &detect,
        &mesh,
        &crate::config::LandmarkerPlan::Auto,
        &gpus,
    )
    .unwrap();
    let mut cam = super::super::camera::open_camera(crate::config::CameraSetup {
        index: 0,
        width: 640,
        height: 480,
        fps: 30,
        format: "YUYV".into(),
    })
    .unwrap();
    // A cold MJPEG stream hands out truncated frames; grab a few and use the last.
    let mut image = None;
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(400));
        if let Ok(frame) = cam.frame() {
            image = Some(
                frame
                    .decode_image::<nokhwa::pixel_format::RgbAFormat>()
                    .unwrap(),
            );
        }
    }
    let image = image.expect("no camera frame");
    let (w, h) = (image.width(), image.height());
    let rgba = image.into_raw();
    let pts = lm
        .lock()
        .unwrap()
        .run(&rgba, w, h)
        .expect("no face on camera");
    std::fs::write(
        "target/testdata/live_camera_raw.bmp",
        to_bmp(&rgba, w, h, None),
    )
    .unwrap();
    std::fs::write(
        "target/testdata/live_camera.bmp",
        to_bmp(&rgba, w, h, Some(&pts)),
    )
    .unwrap();
    let mut text = format!("{w} {h}\n");
    for p in &pts {
        text += &format!("{} {}\n", p[0], p[1]);
    }
    std::fs::write("target/testdata/live_pts.txt", text).unwrap();
    let (eye_l, eye_r) = (pts[33], pts[263]);
    println!(
        "ep {ep} | frame {w}x{h} | eye span dx {:.3} dy {:.3}",
        eye_r[0] - eye_l[0],
        eye_r[1] - eye_l[1]
    );
}

/// RGBA frame -> bottom-up BGR BMP, with 3x3 green dots at landmarks
/// (same pixel mapping the window shader uses: p.x*w, p.y*h, top-left).
fn to_bmp(rgba: &[u8], w: u32, h: u32, pts: Option<&[Point]>) -> Vec<u8> {
    let mut out = rgba.to_vec();
    if let Some(pts) = pts {
        for p in pts {
            let x = (p[0] * w as f32) as i32;
            let y = (p[1] * h as f32) as i32;
            for dy in -1..2 {
                for dx in -1..2 {
                    let (px, py) = (x + dx, y + dy);
                    if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                        let i = ((py as u32 * w + px as u32) * 4) as usize;
                        out[i] = 20;
                        out[i + 1] = 230;
                        out[i + 2] = 80;
                    }
                }
            }
        }
    }
    let mut bmp = vec![0u8; 54 + (w * h * 3) as usize];
    bmp[0..2].copy_from_slice(b"BM");
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&(w as i32).to_le_bytes());
    bmp[22..26].copy_from_slice(&(h as i32).to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
    for v in 0..h {
        for u in 0..w {
            let si = (v as usize * w as usize + u as usize) * 4;
            let bi = 54 + (((h - 1 - v) as usize) * w as usize + u as usize) * 3;
            bmp[bi] = out[si + 2];
            bmp[bi + 1] = out[si + 1];
            bmp[bi + 2] = out[si];
        }
    }
    bmp
}

#[test]
fn second_landmarker_runs_face_when_present() {
    let fixture = std::path::Path::new("tests/fixtures/cc0-face.jpg");
    if !super::super::model_files::fixture_present(fixture) {
        return;
    }
    let Some(asset_root) = crate::assets::root(None).expect("create default asset folders") else {
        eprintln!("SKIPPED: no asset root found");
        return;
    };
    let root = asset_root.join("model");
    let path =
        match super::super::discovery::scan(&root)
            .into_iter()
            .find_map(|entry| match entry {
                crate::assets::scan::Entry::Valid { id, path, .. }
                    if !id.starts_with("mediapipe/") =>
                {
                    Some(path)
                }
                _ => None,
            }) {
            Some(path) => path,
            None => {
                eprintln!("SKIPPED: no second landmarker folder in {}", root.display());
                return;
            }
        };
    let files = super::super::discovery::verify_selected(&path).unwrap();
    let id = path.file_name().unwrap_or_default().to_string_lossy();
    let jpeg = std::fs::read(fixture).unwrap();
    let rgba = nokhwa::utils::mjpeg_to_rgb(&jpeg, true).unwrap();
    let (w, h) = (960u32, 960u32);
    let env = super::super::backend::environment().unwrap();
    let detect = files.detect_path.to_string_lossy();
    let mesh = files.mesh_path.to_string_lossy();
    let mut lm = Landmarker::new(
        env,
        &detect,
        &mesh,
        Vec::<ort::ep::ExecutionProviderDispatch>::new(),
    )
    .unwrap();
    let pts = lm
        .run(&rgba, w, h)
        .expect("second landmarker must produce a face");
    println!(
        "second landmarker id={id} path={} landmarks={} eyes={:?} {:?} nose={:?}",
        path.display(),
        pts.len(),
        pts[33],
        pts[263],
        pts[1]
    );
    assert!(!pts.is_empty());
    assert!(
        pts.iter()
            .all(|p| p.iter().all(|value| f32::is_finite(*value)))
    );
}
