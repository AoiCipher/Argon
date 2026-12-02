use std::error::Error;
use std::time::{Duration, Instant};

use crate::settings::Settings;

use super::discovery::LandmarkerChoice;
use super::face::filter::GROUP_NAMES;
use super::runtime::RuntimeChoice;
use super::source::StartRequest;

const WINDOW: Duration = Duration::from_secs(5);
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy)]
struct Sample {
    time: Instant,
    raw: [f32; 12],
    filtered: [f32; 12],
}

#[derive(Debug, Default)]
pub(crate) struct JitterMeter {
    samples: Vec<Sample>,
    last_sequence: Option<u64>,
    last_report: Option<Instant>,
}

impl JitterMeter {
    pub(crate) fn push(&mut self, sequence: u64, raw: [f32; 12], filtered: [f32; 12]) {
        if self.last_sequence == Some(sequence) {
            return;
        }
        self.last_sequence = Some(sequence);
        let now = Instant::now();
        self.samples
            .retain(|sample| now.duration_since(sample.time) <= WINDOW);
        self.samples.push(Sample {
            time: now,
            raw,
            filtered,
        });
    }

    pub(crate) fn report_due(&self) -> bool {
        self.last_report
            .is_none_or(|last| last.elapsed() >= REPORT_INTERVAL)
    }

    pub(crate) fn report(&mut self) -> Option<String> {
        self.last_report = Some(Instant::now());
        if self.samples.len() < 2 {
            return None;
        }
        let mut line = String::from("tracking-jitter:");
        for (group, name) in GROUP_NAMES.iter().enumerate() {
            let raw = std_dev(&self.samples, group, true);
            let filtered = std_dev(&self.samples, group, false);
            line.push_str(&format!(" {name} raw={raw:.5} filtered={filtered:.5}"));
        }
        Some(line)
    }
}

fn std_dev(samples: &[Sample], group: usize, raw: bool) -> f32 {
    let channels = group_channels(group);
    let mut peak: f32 = 0.0;
    for channel in channels {
        let mean = samples
            .iter()
            .map(|sample| value(sample, *channel, raw))
            .sum::<f32>()
            / samples.len() as f32;
        let variance = samples
            .iter()
            .map(|sample| (value(sample, *channel, raw) - mean).powi(2))
            .sum::<f32>()
            / samples.len() as f32;
        peak = peak.max(variance.sqrt());
    }
    peak
}

fn value(sample: &Sample, channel: usize, raw: bool) -> f32 {
    if raw {
        sample.raw[channel]
    } else {
        sample.filtered[channel]
    }
}

fn group_channels(group: usize) -> &'static [usize] {
    match group {
        0 => &[9, 10, 11],
        1 => &[6, 7, 8],
        2 => &[4, 5],
        3 => &[2, 3],
        _ => &[0, 1],
    }
}

/// Samples the live camera for the requested number of seconds and prints the
/// same grouped standard deviations the debug metric prints every 5 s.
pub(crate) fn sample_live(
    model: LandmarkerChoice,
    runtime: RuntimeChoice,
    mut settings: Settings,
    seconds: f32,
) -> Result<(), Box<dyn Error>> {
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err("--tracking-jitter needs a positive number of seconds".into());
    }
    settings.camera.no_infer = false;
    settings.camera.no_camera = false;
    let camera = super::camera_service(
        std::sync::Arc::new(std::sync::Mutex::new(Some(model))),
        runtime,
        false,
        false,
        settings.clone(),
        |_| {},
    );
    let generation = camera.start(StartRequest {
        index: settings.camera.index,
        width: settings.camera.width,
        height: settings.camera.height,
        fps: settings.camera.fps,
        format: settings.camera.format.clone(),
    })?;
    let deadline = Instant::now() + Duration::from_secs_f32(seconds);
    let mut meter = JitterMeter::default();
    let mut next_report = Instant::now() + Duration::from_secs(5);
    crate::logging::cli("tracking-jitter: sit still while the camera samples");
    while Instant::now() < deadline {
        let status = camera.status();
        if status.generation == generation && status.not_responding {
            crate::logging::cli("tracking-jitter: camera stopped responding");
            break;
        }
        if let Some(tracking) = camera.tracking()
            && tracking.generation == generation
        {
            meter.push(tracking.sequence, tracking.raw, tracking.filtered);
        }
        if Instant::now() >= next_report {
            next_report += Duration::from_secs(5);
            if let Some(line) = meter.report() {
                crate::logging::cli(&line);
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = camera.stop();
    camera.shutdown();
    if let Some(line) = meter.report() {
        crate::logging::cli(&line);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
}
