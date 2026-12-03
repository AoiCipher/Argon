use super::*;

#[test]
fn output_count_selects_one_known_layout() {
    assert_eq!(FaceLayout::from_count(478), Some(FaceLayout::Mesh478));
    assert_eq!(FaceLayout::from_count(468), Some(FaceLayout::Mesh468));
    assert_eq!(FaceLayout::from_count(467), None);
    assert_eq!(FaceLayout::from_count(0), None);
}

#[test]
fn base_indices_stay_inside_both_layouts() {
    for layout in [FaceLayout::Mesh478, FaceLayout::Mesh468] {
        let mut indices = vec![
            layout.image_left_eye().outer,
            layout.image_left_eye().inner,
            layout.image_left_eye().upper,
            layout.image_left_eye().lower,
            layout.image_right_eye().outer,
            layout.image_right_eye().inner,
            layout.image_right_eye().upper,
            layout.image_right_eye().lower,
            FaceLayout::BROW_LEFT[0],
            FaceLayout::BROW_RIGHT[2],
            FaceLayout::MOUTH_LEFT,
            FaceLayout::MOUTH_RIGHT,
            FaceLayout::MOUTH_UPPER,
            FaceLayout::MOUTH_LOWER,
            FaceLayout::NOSE_TIP,
            FaceLayout::CHIN,
            FaceLayout::FACE_LEFT,
            FaceLayout::FACE_RIGHT,
        ];
        indices.sort_unstable();
        assert!(indices[0] < layout.count());
        assert!(indices.last().is_some_and(|&index| index < layout.count()));
    }
}

#[test]
fn iris_indices_exist_only_on_478() {
    let mesh = FaceLayout::Mesh478;
    for iris in [
        mesh.image_left_iris().unwrap(),
        mesh.image_right_iris().unwrap(),
    ] {
        assert!(iris.center < mesh.count());
        assert!(iris.ring.iter().all(|&index| index < mesh.count()));
    }
    assert!(FaceLayout::Mesh468.image_left_iris().is_none());
    assert!(FaceLayout::Mesh468.image_right_iris().is_none());
}
