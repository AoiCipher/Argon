use super::plane_size;

#[test]
fn yuv_planes_are_half_size_and_round_up() {
    assert_eq!(plane_size(0, 1920, 1080), (1920, 1080));
    assert_eq!(plane_size(1, 1920, 1080), (960, 540));
    assert_eq!(plane_size(2, 1919, 1081), (960, 541));
}
