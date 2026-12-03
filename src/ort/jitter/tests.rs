use super::*;

#[test]
fn duplicate_frames_are_ignored_and_report_needs_two_samples() {
    let mut meter = JitterMeter::default();
    meter.push(1, [1.0; 12], [1.0; 12]);
    meter.push(1, [9.0; 12], [9.0; 12]);
    assert_eq!(meter.samples.len(), 1);
    assert!(meter.report().is_none());
    meter.push(2, [1.0; 12], [1.0; 12]);
    assert!(
        meter
            .report()
            .is_some_and(|line| line.contains("head raw="))
    );
}

#[test]
fn noise_reduction_is_visible_in_the_report() {
    let mut meter = JitterMeter::default();
    for index in 0..20 {
        let noise = if index % 2 == 0 { 1.0 } else { -1.0 };
        meter.push(index, [noise; 12], [noise * 0.1; 12]);
    }
    let line = meter.report().expect("report exists");
    assert!(line.contains("head raw=1.00000 filtered=0.10000"), "{line}");
}
