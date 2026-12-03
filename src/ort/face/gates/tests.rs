use super::*;

const EYE_RATIO: f32 = 0.56;

fn config() -> GateConfig {
    GateConfig {
        acquire: 0.6,
        lose: 0.4,
        grace: Duration::from_millis(150),
        min_area: 0.01,
        max_area: 0.9,
        min_eye_ratio: 0.35,
        max_eye_ratio: 0.85,
        max_head_deg_per_s: 900.0,
        max_channel_jump: 0.6,
        ride_over: Duration::from_millis(100),
    }
}

#[test]
fn hysteresis_holds_across_a_short_dip() {
    let mut gate = TrackingGate::new();
    let start = Instant::now();
    assert_eq!(
        gate.evaluate(config(), start, 0.7, 0.2, EYE_RATIO, [0.0; 3], [0.5; 12]),
        GateDecision::Accept
    );
    assert_eq!(
        gate.evaluate(
            config(),
            start + Duration::from_millis(100),
            0.3,
            0.2,
            EYE_RATIO,
            [0.0; 3],
            [0.5; 12]
        ),
        GateDecision::Accept
    );
}

#[test]
fn implausible_jump_is_rejected_then_caps() {
    let mut gate = TrackingGate::new();
    let start = Instant::now();
    let mut channels = [0.0; 12];
    gate.evaluate(config(), start, 0.7, 0.2, EYE_RATIO, [0.0; 3], channels);
    channels[9] = 0.8;
    assert_eq!(
        gate.evaluate(
            config(),
            start + Duration::from_millis(16),
            0.7,
            0.2,
            EYE_RATIO,
            [0.0; 3],
            channels
        ),
        GateDecision::Hold
    );
    for _ in 0..4 {
        gate.evaluate(
            config(),
            start + Duration::from_millis(32),
            0.7,
            0.2,
            EYE_RATIO,
            [0.0; 3],
            channels,
        );
    }
    let stats = gate.stats();
    assert!(stats.rejected_frames >= 3);
    assert_eq!(stats.rejected_channel_jump, stats.rejected_frames);
}

#[test]
fn implausible_eye_ratio_is_rejected() {
    let mut gate = TrackingGate::new();
    let start = Instant::now();
    assert_eq!(
        gate.evaluate(config(), start, 0.7, 0.2, EYE_RATIO, [0.0; 3], [0.5; 12]),
        GateDecision::Accept
    );
    assert_eq!(
        gate.evaluate(
            config(),
            start + Duration::from_millis(16),
            0.7,
            0.2,
            0.1,
            [0.0; 3],
            [0.5; 12]
        ),
        GateDecision::Hold
    );
    assert_eq!(gate.stats().rejected_eye_ratio, 1);
}

#[test]
fn presence_stats_cover_every_frame() {
    let mut gate = TrackingGate::new();
    let start = Instant::now();
    for (index, presence) in [0.2, 0.5, 0.8].iter().enumerate() {
        gate.evaluate(
            config(),
            start + Duration::from_millis(index as u64 * 16),
            *presence,
            0.2,
            EYE_RATIO,
            [0.0; 3],
            [0.5; 12],
        );
    }
    let stats = gate.stats();
    assert_eq!(stats.presence_min, 0.2);
    assert!((stats.presence_mean - 0.5).abs() < 1e-6);
}

#[test]
fn ride_over_holds_short_drops_then_leaves_on_time() {
    let mut gate = TrackingGate::new();
    let start = Instant::now();
    gate.evaluate(config(), start, 0.7, 0.2, EYE_RATIO, [0.0; 3], [0.5; 12]);
    for millis in [16, 32, 48] {
        assert_eq!(
            gate.evaluate(
                config(),
                start + Duration::from_millis(millis),
                0.7,
                1.0,
                EYE_RATIO,
                [0.0; 3],
                [0.5; 12]
            ),
            GateDecision::Hold
        );
    }
    assert_eq!(
        gate.evaluate(
            config(),
            start + Duration::from_millis(120),
            0.7,
            1.0,
            EYE_RATIO,
            [0.0; 3],
            [0.5; 12]
        ),
        GateDecision::Reject
    );
}

#[test]
fn channel_jump_limit_scales_with_solve_interval() {
    let mut gate = TrackingGate::new();
    let start = Instant::now();
    let mut channels = [0.0; 12];
    gate.evaluate(config(), start, 0.7, 0.2, EYE_RATIO, [0.0; 3], channels);
    channels[0] = 1.2;
    let slow = GateConfig {
        ride_over: Duration::from_millis(500),
        ..config()
    };
    assert_eq!(
        gate.evaluate(
            slow,
            start + Duration::from_millis(80),
            0.7,
            0.2,
            EYE_RATIO,
            [0.0; 3],
            channels
        ),
        GateDecision::Accept
    );
}
