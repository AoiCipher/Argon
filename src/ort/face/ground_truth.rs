//! Ground-truth checks built from the physical landmark setup, independent of
//! the solver's own helpers. The expected directions and ranges come from the
//! sidecar mappings of the bundled sample characters and the fixed fallback.

use ayagami::core::*;
use ayagami::file::ParsedModel;
use ayagami_render::ParamInfo;

use crate::model::{ModelBundle, ParamHost, TrackingBinding, TrackingFrame};
use crate::ort::face::Point;
use crate::ort::face::solver::FaceSolver;

const W: u32 = 160;
const H: u32 = 90;

fn neutral_points() -> [[f32; 3]; 478] {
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

fn to_points(points: &[[f32; 3]; 478]) -> Vec<Point> {
    let aspect = W as f32 / H as f32;
    points
        .iter()
        .map(|p| [0.5 + p[0] / aspect, 0.5 + p[1], p[2] / aspect])
        .collect()
}

fn solve_after_neutral(points: &[[f32; 3]; 478]) -> TrackingFrame {
    let mut solver = FaceSolver::new();
    let neutral = to_points(&neutral_points());
    solver.solve(&neutral, W, H).expect("neutral solves");
    solver
        .solve(&to_points(points), W, H)
        .expect("target solves")
}

#[test]
fn full_gaze_reaches_the_required_eye_right_x_channel() {
    let mut points = neutral_points();
    points[468][0] += 0.06;
    let frame = solve_after_neutral(&points);
    assert!(
        frame.eye_right_x.abs() >= 0.6,
        "full gaze channel too low: {}",
        frame.eye_right_x
    );
    assert!(frame.valid[4]);
}

#[test]
fn mouth_open_reaches_the_required_channel() {
    let mut points = neutral_points();
    points[14][1] += 0.06;
    let frame = solve_after_neutral(&points);
    assert!(
        frame.mouth_open >= 0.6,
        "mouth open channel too low: {}",
        frame.mouth_open
    );
}

#[test]
fn smile_moves_the_mouth_smile_channel() {
    let mut points = neutral_points();
    points[61][1] -= 0.03;
    points[291][1] -= 0.03;
    let frame = solve_after_neutral(&points);
    assert!(
        frame.mouth_smile > 0.6,
        "smile channel too low: {}",
        frame.mouth_smile
    );
}

#[test]
fn relaxed_neutral_lands_on_every_parameter_default() {
    let Some(model3) = crate::model::character_asset("hiyori_vts/hiyori.model3.json") else {
        return;
    };
    let Some(moc3) = crate::model::character_asset("hiyori_vts/hiyori.moc3") else {
        return;
    };
    let bundle = ModelBundle::load(&model3);
    let mut moc = std::fs::File::open(moc3).expect("moc3 exists");
    let model = ParsedModel::load(&mut moc).expect("valid moc3");
    let params = model
        .params()
        .into_iter()
        .map(|param| ParamInfo {
            uid: param.uid(),
            id: param.id().to_string(),
            min: param.min(),
            max: param.max(),
            default: param.default(),
        })
        .collect();
    let mut host = ParamHost::new(params);
    let binding = TrackingBinding::new(&bundle, host.registry());
    let frame = solve_after_neutral(&neutral_points());
    assert_eq!(frame.values(), crate::ort::face::calibration::REST);
    host.begin_frame();
    binding.apply(&frame, &mut host, 1.0);
    for uid in binding.mapped_uids() {
        assert!(
            (host.get(uid) - host.base(uid)).abs() < 0.001,
            "neutral moved parameter {uid}: {} -> {}",
            host.base(uid),
            host.get(uid)
        );
    }
}
