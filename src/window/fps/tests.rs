use super::*;

#[test]
fn steady_frames_report_their_rate() {
    let mut counter = FpsCounter::new();
    let start = Instant::now();
    assert_eq!(counter.frame(start), None);
    let mut reported = None;
    for step in 1..40 {
        reported = counter.frame(start + Duration::from_millis(step * 100));
    }
    assert_eq!(reported, Some(10));
}

#[test]
fn low_fps_warning_has_a_switch_and_a_threshold() {
    assert!(is_low(20, 40, true));
    assert!(!is_low(41, 40, true));
    assert!(!is_low(20, 40, false));
    assert!(!is_low(20, 0, true));
    assert!((0.0..=1.0).contains(&warning_intensity()));
}

#[test]
fn a_paused_preview_starts_a_new_sample() {
    let mut counter = FpsCounter::new();
    let start = Instant::now();
    counter.frame(start);
    counter.frame(start + Duration::from_millis(100));
    assert_eq!(counter.frame(start + Duration::from_secs(2)), None);
}
