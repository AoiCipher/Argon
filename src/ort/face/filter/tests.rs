use super::*;

fn step(config: FilterConfig, group: usize, target: f32, dt: f32, frames: usize) -> Vec<f32> {
    let mut filter = OneEuro::new();
    (0..frames)
        .map(|_| filter.next(target, dt, config.groups[group]))
        .collect()
}

fn rise_time(values: &[f32], target: f32, fraction: f32) -> Option<usize> {
    values
        .iter()
        .position(|value| *value >= target * fraction)
        .map(|index| index + 1)
}

#[test]
fn medium_preset_cuts_static_noise_by_four_times() {
    let config = PRESETS[FilterPreset::Medium as usize];
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let raw: Vec<f32> = (0..300)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed as f32 / u64::MAX as f32 - 0.5) * 0.2 + 10.0
        })
        .collect();
    let mut filter = ChannelFilters::new();
    let filtered: Vec<f32> = raw
        .iter()
        .map(|value| filter.apply([*value; 12], 1.0 / 30.0, 0, config)[6])
        .collect();
    let std = |values: &[f32]| {
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        (values
            .iter()
            .map(|value| (value - mean).powi(2))
            .sum::<f32>()
            / values.len() as f32)
            .sqrt()
    };
    let reduction = std(&raw[60..]) / std(&filtered[60..]);
    assert!(
        reduction >= 4.0,
        "static noise reduction only {reduction:.2}x"
    );
}

#[test]
fn medium_head_step_reaches_ninety_percent_under_100ms() {
    let values = step(PRESETS[2], 1, 20.0, 1.0 / 30.0, 12);
    let frames = rise_time(&values, 20.0, 0.9).expect("head step reaches target");
    assert!(frames <= 3, "head step took {} frames", frames);
    assert!(
        values.iter().copied().fold(0.0, f32::max) <= 21.0,
        "head overshoot"
    );
}

#[test]
fn medium_head_follows_a_steady_turn() {
    let config = PRESETS[2];
    let mut filter = OneEuro::new();
    let mut target = 0.0;
    let mut filtered = 0.0;
    for frame in 1..=60 {
        target = 10.0 * frame as f32 / 30.0;
        filtered = filter.next(target, 1.0 / 30.0, config.groups[1]);
    }
    assert!(
        target - filtered < 2.0,
        "steady head turn lagged by {} degrees",
        target - filtered
    );
}

#[test]
fn medium_eyes_step_reaches_ninety_percent_under_70ms() {
    let values = step(PRESETS[2], 3, 1.0, 1.0 / 30.0, 8);
    let frames = rise_time(&values, 1.0, 0.9).expect("eye step reaches target");
    assert!(frames <= 2, "eye step took {} frames", frames);
}

#[test]
fn low_preset_follows_a_one_frame_blink() {
    let config = PRESETS[FilterPreset::Low as usize];
    let mut values = [1.0; 12];
    let mut filter = ChannelFilters::new();
    let mut eye = 0.0;
    for _ in 0..10 {
        eye = filter.apply(values, 1.0 / 30.0, 1, config)[2];
    }
    assert!(eye > 0.9);
    values[2] = 0.0;
    eye = filter.apply(values, 1.0 / 30.0, 1, config)[2];
    assert!(eye < 0.25, "closed eye reached {eye} after one frame");
    values[2] = 1.0;
    eye = filter.apply(values, 1.0 / 30.0, 1, config)[2];
    assert!(eye > 0.8, "open eye reached {eye} after one frame");
}

#[test]
fn filter_resets_on_epoch_change() {
    let config = PRESETS[2];
    let mut filter = ChannelFilters::new();
    let first = filter.apply([0.0; 12], 1.0 / 30.0, 1, config);
    let settled = filter.apply([20.0; 12], 1.0 / 30.0, 1, config);
    assert!(settled[6] > first[6]);
    let reset = filter.apply([0.0; 12], 1.0 / 30.0, 2, config);
    assert_eq!(reset[6], 0.0, "new epoch must not slide from the old value");
}

#[test]
fn off_preset_passes_values_through() {
    let values = [
        1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0,
    ];
    let mut filter = ChannelFilters::new();
    assert_eq!(filter.apply(values, 1.0 / 30.0, 0, PRESETS[0]), values);
}
