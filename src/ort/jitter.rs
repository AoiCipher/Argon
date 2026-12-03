use std::time::{Duration, Instant};

use super::face::filter::GROUP_NAMES;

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

#[cfg(test)]
mod tests;
