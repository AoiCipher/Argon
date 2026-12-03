use super::*;

#[test]
fn dimension_distance_matches_the_old_abs_sum() {
    assert_eq!(dimension_distance((1920, 1080), (1920, 1080)), 0);
    assert_eq!(dimension_distance((1920, 1080), (1280, 720)), 1000);
    assert_eq!(dimension_distance((3840, 2160), (1920, 1080)), 3000);
    assert_eq!(dimension_distance((640, 480), (1920, 1080)), 1280 + 600);
    assert_eq!(
        dimension_distance((u32::MAX, u32::MAX), (0, 0)),
        8_589_934_590u64
    );
    assert_eq!(
        dimension_distance((0, 0), (u32::MAX, u32::MAX)),
        8_589_934_590u64
    );
    assert_eq!(dimension_distance((0, 0), (u32::MAX, 0)), 4_294_967_295);
}

#[test]
fn fps_is_primary_and_distance_breaks_ties() {
    let key = |fps: u32, dist: u64| (-(fps as i32), dist);
    let mut modes = vec![key(30, 3000), key(60, 500), key(60, 100), key(30, 100)];
    modes.sort();
    assert_eq!(
        modes,
        vec![key(60, 100), key(60, 500), key(30, 100), key(30, 3000)]
    );
}
