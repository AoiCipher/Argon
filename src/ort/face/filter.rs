//! One Euro filter for the twelve solved tracking channels. No allocation
//! happens on the per-frame path.

use std::f32::consts::PI;

use crate::settings::FilterSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilterPreset {
    Off,
    Low,
    Medium,
    High,
}

impl FilterPreset {
    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "off" => Self::Off,
            "low" => Self::Low,
            "high" => Self::High,
            _ => Self::Medium,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct GroupConfig {
    pub min_cutoff: f32,
    pub beta: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FilterConfig {
    pub groups: [GroupConfig; 5],
}

/// Channel order: brows, eyes, gaze, head, mouth.
const GROUP_OF: [usize; 12] = [4, 4, 3, 3, 2, 2, 1, 1, 1, 0, 0, 0];
pub(crate) const GROUP_NAMES: [&str; 5] = ["mouth", "head", "gaze", "eyes", "brows"];

const PRESETS: [FilterConfig; 4] = [
    FilterConfig {
        groups: [GroupConfig {
            min_cutoff: 0.0,
            beta: 0.0,
        }; 5],
    },
    FilterConfig {
        groups: [
            GroupConfig {
                min_cutoff: 3.0,
                beta: 0.02,
            },
            GroupConfig {
                min_cutoff: 1.2,
                beta: 0.04,
            },
            GroupConfig {
                min_cutoff: 3.0,
                beta: 0.03,
            },
            GroupConfig {
                min_cutoff: 18.0,
                beta: 0.01,
            },
            GroupConfig {
                min_cutoff: 4.0,
                beta: 0.02,
            },
        ],
    },
    FilterConfig {
        groups: [
            GroupConfig {
                min_cutoff: 3.0,
                beta: 0.02,
            },
            GroupConfig {
                min_cutoff: 0.3,
                beta: 0.1,
            },
            GroupConfig {
                min_cutoff: 1.5,
                beta: 0.04,
            },
            GroupConfig {
                min_cutoff: 14.0,
                beta: 0.01,
            },
            GroupConfig {
                min_cutoff: 2.0,
                beta: 0.02,
            },
        ],
    },
    FilterConfig {
        groups: [
            GroupConfig {
                min_cutoff: 1.2,
                beta: 0.02,
            },
            GroupConfig {
                min_cutoff: 0.25,
                beta: 0.05,
            },
            GroupConfig {
                min_cutoff: 0.8,
                beta: 0.04,
            },
            GroupConfig {
                min_cutoff: 12.0,
                beta: 0.01,
            },
            GroupConfig {
                min_cutoff: 1.5,
                beta: 0.02,
            },
        ],
    },
];

impl FilterConfig {
    pub(crate) fn from_settings(settings: &FilterSettings) -> Self {
        let preset = FilterPreset::parse(&settings.preset);
        let mut config = PRESETS[preset as usize];
        let override_group = |group: &mut GroupConfig, min: Option<f32>, beta: Option<f32>| {
            if let Some(value) = min {
                group.min_cutoff = value.max(0.01);
            }
            if let Some(value) = beta {
                group.beta = value.max(0.0);
            }
        };
        override_group(
            &mut config.groups[1],
            settings.head_min_cutoff,
            settings.head_beta,
        );
        override_group(
            &mut config.groups[2],
            settings.gaze_min_cutoff,
            settings.gaze_beta,
        );
        override_group(
            &mut config.groups[0],
            settings.mouth_min_cutoff,
            settings.mouth_beta,
        );
        override_group(
            &mut config.groups[3],
            settings.eyes_min_cutoff,
            settings.eyes_beta,
        );
        override_group(
            &mut config.groups[4],
            settings.brows_min_cutoff,
            settings.brows_beta,
        );
        config
    }

    pub(crate) fn enabled(&self) -> bool {
        self.groups[1].min_cutoff > 0.0
    }
}

#[derive(Debug, Clone, Copy)]
struct OneEuro {
    initialized: bool,
    raw: f32,
    filtered: f32,
    derivative: f32,
}

impl OneEuro {
    const fn new() -> Self {
        Self {
            initialized: false,
            raw: 0.0,
            filtered: 0.0,
            derivative: 0.0,
        }
    }

    fn next(&mut self, value: f32, dt: f32, config: GroupConfig) -> f32 {
        if !value.is_finite() {
            return self.filtered;
        }
        let dt = dt.clamp(1.0 / 480.0, 0.25);
        if !self.initialized {
            self.initialized = true;
            self.raw = value;
            self.filtered = value;
            self.derivative = 0.0;
            return value;
        }
        let derivative = (value - self.raw) / dt;
        let derivative_alpha = alpha(1.0, dt);
        let smoothed_derivative =
            derivative_alpha * derivative + (1.0 - derivative_alpha) * self.derivative;
        let cutoff = config.min_cutoff + config.beta * smoothed_derivative.abs();
        let value_alpha = alpha(cutoff, dt);
        self.raw = value;
        self.filtered += value_alpha * (value - self.filtered);
        self.derivative = smoothed_derivative;
        self.filtered
    }
}

fn alpha(cutoff: f32, dt: f32) -> f32 {
    let tau = 1.0 / (2.0 * PI * cutoff.max(0.001));
    1.0 / (1.0 + tau / dt)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ChannelFilters {
    filters: [OneEuro; 12],
    epoch: u64,
}

impl Default for ChannelFilters {
    fn default() -> Self {
        Self::new()
    }
}

impl ChannelFilters {
    pub(crate) const fn new() -> Self {
        Self {
            filters: [OneEuro::new(); 12],
            epoch: u64::MAX,
        }
    }

    pub(crate) fn apply(
        &mut self,
        values: [f32; 12],
        dt: f32,
        epoch: u64,
        config: FilterConfig,
    ) -> [f32; 12] {
        if !config.enabled() {
            return values;
        }
        if self.epoch != epoch {
            self.epoch = epoch;
            for filter in &mut self.filters {
                *filter = OneEuro::new();
            }
        }
        let mut out = [0.0; 12];
        for (index, value) in values.into_iter().enumerate() {
            out[index] = self.filters[index].next(value, dt, config.groups[GROUP_OF[index]]);
        }
        out
    }
}

#[cfg(test)]
mod tests;
