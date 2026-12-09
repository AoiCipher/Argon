use super::*;

fn setup(width: u32, height: u32, fps: u32, format: &str) -> CameraSetup {
    CameraSetup {
        index: 0,
        width,
        height,
        fps,
        format: format.to_string(),
    }
}

fn mode(width: u32, height: u32, format: FrameFormat, fps: u32) -> CameraFormat {
    CameraFormat::new_from(width, height, format, fps)
}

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
fn exact_requested_mode_wins() {
    let formats = [
        mode(1920, 1080, FrameFormat::YUYV, 30),
        mode(640, 480, FrameFormat::YUYV, 30),
        mode(640, 480, FrameFormat::NV12, 30),
    ];
    let config = setup(640, 480, 30, "YUYV");
    let chosen = closest_mode(&formats, &config, Some(FrameFormat::YUYV));
    assert_eq!(chosen, Some(mode(640, 480, FrameFormat::YUYV, 30)));
}

#[test]
fn resolution_beats_format_when_the_exact_mode_is_absent() {
    let formats = [
        mode(1920, 1080, FrameFormat::YUYV, 30),
        mode(640, 480, FrameFormat::NV12, 30),
    ];
    let config = setup(640, 480, 30, "YUYV");
    let chosen = closest_mode(&formats, &config, Some(FrameFormat::YUYV));
    assert_eq!(chosen, Some(mode(640, 480, FrameFormat::NV12, 30)));
}

#[test]
fn requested_format_wins_at_the_requested_size() {
    let formats = [
        mode(640, 480, FrameFormat::NV12, 30),
        mode(640, 480, FrameFormat::YUYV, 15),
    ];
    let config = setup(640, 480, 30, "YUYV");
    let chosen = closest_mode(&formats, &config, Some(FrameFormat::YUYV));
    assert_eq!(chosen, Some(mode(640, 480, FrameFormat::YUYV, 15)));
}

#[test]
fn frame_rate_breaks_ties_at_the_same_size() {
    let formats = [
        mode(640, 480, FrameFormat::YUYV, 15),
        mode(640, 480, FrameFormat::YUYV, 60),
    ];
    let config = setup(640, 480, 30, "YUYV");
    let chosen = closest_mode(&formats, &config, Some(FrameFormat::YUYV));
    assert_eq!(chosen, Some(mode(640, 480, FrameFormat::YUYV, 15)));
}

#[test]
fn no_supported_mode_means_no_selection() {
    let config = setup(640, 480, 30, "YUYV");
    assert_eq!(closest_mode(&[], &config, Some(FrameFormat::YUYV)), None);
}
