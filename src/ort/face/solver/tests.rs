use super::*;

const W: u32 = 160;
const H: u32 = 90;

fn physical() -> [[f32; 3]; 478] {
    let mut p = [[0.5, 0.5, 0.0]; 478];
    let set = |p: &mut [[f32; 3]; 478], index: usize, value: [f32; 3]| p[index] = value;
    set(&mut p, 33, [-0.18, -0.07, -0.50]);
    set(&mut p, 133, [-0.07, -0.07, -0.53]);
    set(&mut p, 159, [-0.13, -0.13, -0.53]);
    set(&mut p, 145, [-0.13, -0.01, -0.52]);
    set(&mut p, 263, [0.18, -0.07, -0.50]);
    set(&mut p, 362, [0.07, -0.07, -0.53]);
    set(&mut p, 386, [0.13, -0.13, -0.53]);
    set(&mut p, 374, [0.13, -0.01, -0.52]);
    for (index, value) in [
        (70, [-0.18, -0.16, -0.50]),
        (63, [-0.13, -0.17, -0.52]),
        (105, [-0.08, -0.16, -0.50]),
        (300, [0.18, -0.16, -0.50]),
        (293, [0.13, -0.17, -0.52]),
        (334, [0.08, -0.16, -0.50]),
    ] {
        set(&mut p, index, value);
    }
    set(&mut p, 61, [-0.10, 0.20, -0.48]);
    set(&mut p, 291, [0.10, 0.20, -0.48]);
    set(&mut p, 13, [0.0, 0.21, -0.50]);
    set(&mut p, 14, [0.0, 0.25, -0.48]);
    set(&mut p, 1, [0.0, 0.04, -0.62]);
    set(&mut p, 152, [0.0, 0.32, -0.50]);
    set(&mut p, 234, [-0.32, 0.0, -0.45]);
    set(&mut p, 454, [0.32, 0.0, -0.45]);
    set(&mut p, 468, [0.10, -0.07, -0.56]);
    for (index, value) in [
        (469, [0.112, -0.07, -0.56]),
        (470, [0.10, -0.058, -0.56]),
        (471, [0.088, -0.07, -0.56]),
        (472, [0.10, -0.082, -0.56]),
    ] {
        set(&mut p, index, value);
    }
    set(&mut p, 473, [-0.13, -0.07, -0.56]);
    for (index, value) in [
        (474, [-0.118, -0.07, -0.56]),
        (475, [-0.13, -0.058, -0.56]),
        (476, [-0.142, -0.07, -0.56]),
        (477, [-0.13, -0.082, -0.56]),
    ] {
        set(&mut p, index, value);
    }
    p
}

fn rotate(p: [f32; 3], yaw: f32, pitch: f32, roll: f32) -> [f32; 3] {
    let (cy, sy) = (yaw.to_radians().cos(), yaw.to_radians().sin());
    let (cp, sp) = (pitch.to_radians().cos(), pitch.to_radians().sin());
    let (cr, sr) = (roll.to_radians().cos(), roll.to_radians().sin());
    let x = cy * p[0] + sy * p[2];
    let z0 = -sy * p[0] + cy * p[2];
    let y = cp * p[1] - sp * z0;
    let z = sp * p[1] + cp * z0;
    [cr * x - sr * y, sr * x + cr * y, z]
}

fn landmarks(rotate_by: impl Fn([f32; 3]) -> [f32; 3]) -> Vec<Point> {
    let aspect = W as f32 / H as f32;
    physical()
        .map(|p| {
            let q = rotate_by(p);
            [0.5 + q[0] / aspect, 0.5 + q[1], q[2] / aspect]
        })
        .to_vec()
}

fn solved(points: &[Point]) -> SolvedChannels {
    let mut solver = FaceSolver::new();
    let neutral = solver
        .solve_detailed(&landmarks(std::convert::identity), W, H)
        .expect("neutral solves");
    assert_eq!(neutral.frame.values(), REST);
    solver
        .solve_detailed(points, W, H)
        .expect("rotated face solves")
}

#[test]
fn yaw_is_recovered_with_the_mirror_rule_sign() {
    for &degrees in &[10.0, 20.0, 30.0, -10.0, -20.0, -30.0] {
        let points = landmarks(|p| rotate(p, degrees, 0.0, 0.0));
        let values = solved(&points).frame.values();
        assert!(
            (values[6] - degrees).abs() < 1.5,
            "yaw {degrees}: {:?}",
            &values[6..9]
        );
        assert!(values[7].abs() < 2.0 && values[8].abs() < 2.0);
    }
}

#[test]
fn pitch_up_is_positive_face_angle_y() {
    for &degrees in &[10.0, 20.0, 30.0, -10.0, -20.0, -30.0] {
        let points = landmarks(|p| rotate(p, 0.0, -degrees, 0.0));
        let values = solved(&points).frame.values();
        assert!(
            (values[7] - degrees).abs() < 1.5,
            "pitch {degrees}: {:?}",
            &values[6..9]
        );
        assert!(values[6].abs() < 2.0 && values[8].abs() < 2.0);
    }
}

#[test]
fn roll_is_the_dominant_head_channel() {
    for &degrees in &[10.0, 20.0, 30.0, -10.0, -20.0, -30.0] {
        let points = landmarks(|p| rotate(p, 0.0, 0.0, -degrees));
        let values = solved(&points).frame.values();
        assert!(
            (values[8] - degrees).abs() < 1.5,
            "roll {degrees}: {:?}",
            &values[6..9]
        );
        assert!(values[6].abs() < 2.0 && values[7].abs() < 2.0);
    }
}

#[test]
fn eye_open_brow_gaze_and_mouth_have_the_expected_signs() {
    let mut closed = physical();
    for index in [159, 386] {
        closed[index][1] = closed[if index == 159 { 145 } else { 374 }][1];
    }
    let v = solved(&landmarks_physical(&closed)).frame.values();
    assert!(v[2] < REMAINING_EYE && v[3] < REMAINING_EYE, "{v:?}");

    let mut raised = physical();
    for index in [70, 63, 105, 300, 293, 334] {
        raised[index][1] -= 0.04;
    }
    let v = solved(&landmarks_physical(&raised)).frame.values();
    assert!(v[0] > REST[0] && v[1] > REST[1], "{v:?}");

    let mut lowered = physical();
    for index in [70, 63, 105, 300, 293, 334] {
        lowered[index][1] += 0.04;
    }
    let v = solved(&landmarks_physical(&lowered)).frame.values();
    assert!(v[0] < REST[0] && v[1] < REST[1], "{v:?}");

    let mut right = physical();
    right[468][0] -= 0.03;
    let v = solved(&landmarks_physical(&right)).frame.values();
    assert!(
        v[4] < REST[4],
        "looking right keeps a negative image offset: {v:?}"
    );

    let mut up = physical();
    up[468][1] -= 0.035;
    let v = solved(&landmarks_physical(&up)).frame.values();
    assert!(v[5] > REST[5], "looking up is positive: {v:?}");

    let mut open = physical();
    open[14][1] += 0.06;
    let v = solved(&landmarks_physical(&open)).frame.values();
    assert!(v[9] > REST[9] + 0.1, "{v:?}");

    let mut smile = physical();
    smile[61][1] -= 0.03;
    smile[291][1] -= 0.03;
    let v = solved(&landmarks_physical(&smile)).frame.values();
    assert!(v[10] > REST[10], "{v:?}");
}

#[test]
fn eye_ratio_is_outer_eye_span_over_face_width() {
    let solved = solved(&landmarks_physical(&physical()));
    assert!(
        (solved.eye_ratio - 0.5625).abs() < 1e-3,
        "expected 0.5625, got {}",
        solved.eye_ratio
    );
}

const REMAINING_EYE: f32 = 0.25;

fn landmarks_physical(points: &[[f32; 3]; 478]) -> Vec<Point> {
    let aspect = W as f32 / H as f32;
    points
        .iter()
        .map(|p| [0.5 + p[0] / aspect, 0.5 + p[1], p[2] / aspect])
        .collect()
}

#[test]
fn mesh_468_keeps_gaze_at_rest_and_invalid() {
    let mut points = landmarks(std::convert::identity);
    points.truncate(468);
    let solved = solved(&points);
    assert_eq!(solved.frame.eye_right_x, REST[4]);
    assert_eq!(solved.frame.eye_right_y, REST[5]);
    assert!(!solved.frame.valid[4] && !solved.frame.valid[5]);
}

#[test]
fn unsupported_count_disables_tracking() {
    assert!(
        FaceSolver::new()
            .solve(&landmarks(std::convert::identity)[..10], W, H)
            .is_none()
    );
}

#[test]
fn channel_sign_table_covers_all_twelve_channels() {
    assert_eq!(CHANNEL_SIGN.len(), TrackingFrame::INPUT_NAMES.len());
    for (index, &sign) in CHANNEL_SIGN.iter().enumerate() {
        assert_eq!(
            sign.abs(),
            1.0,
            "{} has no sign",
            TrackingFrame::INPUT_NAMES[index]
        );
        let low = sign_channels(
            std::array::from_fn(|slot| {
                if slot == index {
                    REST[slot] - 0.2
                } else {
                    REST[slot]
                }
            }),
            CHANNEL_SIGN,
        );
        let high = sign_channels(
            std::array::from_fn(|slot| {
                if slot == index {
                    REST[slot] + 0.2
                } else {
                    REST[slot]
                }
            }),
            CHANNEL_SIGN,
        );
        if sign > 0.0 {
            assert!(high[index] > low[index]);
        } else {
            assert!(high[index] < low[index]);
        }
    }
}

#[test]
fn synthetic_yaw_reaches_a_positive_param_angle_x() {
    let bundle = crate::model::ModelBundle::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/character/hiyori_vts/hiyori.model3.json"),
    );
    let ids: std::collections::HashSet<String> = bundle
        .mappings()
        .into_iter()
        .map(|mapping| mapping.output)
        .collect();
    let params = ids
        .into_iter()
        .enumerate()
        .map(|(uid, id)| ayagami_render::ParamInfo {
            uid: uid as u32,
            id,
            min: -100.0,
            max: 100.0,
            default: 0.0,
        })
        .collect();
    let mut host = crate::model::ParamHost::new(params);
    let binding = crate::model::TrackingBinding::new(&bundle, host.registry());
    let points = landmarks(|p| rotate(p, 20.0, 0.0, 0.0));
    let frame = solved(&points).frame;
    host.begin_frame();
    binding.apply(&frame, &mut host, 1.0);
    let angle = host
        .registry()
        .uid_of("ParamAngleX")
        .expect("Hiyori has ParamAngleX");
    assert!(
        host.get(angle) > 0.0,
        "turn right gives positive ParamAngleX"
    );
}
