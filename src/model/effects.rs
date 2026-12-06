//! Idle effect modes, configured entirely in settings.toml.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EffectMode {
    Off,
    Auto,
    Always,
}

impl EffectMode {
    fn parse(value: &str) -> Self {
        match value {
            "off" => Self::Off,
            "always" => Self::Always,
            "auto" => Self::Auto,
            other => {
                crate::diag!(
                    "{} unknown effect mode '{other}'; using auto",
                    crate::logging::tag::WARN_EFFECT
                );
                Self::Auto
            }
        }
    }

    pub(crate) fn weight(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::Auto | Self::Always => 1.0,
        }
    }

    fn suppresses_tracking(self) -> bool {
        self == Self::Auto
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Always => "always",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct EffectModes {
    pub(crate) blink: EffectMode,
    eye_close_raw: f32,
    debug: bool,
}

impl EffectModes {
    pub(crate) fn from_settings(settings: &crate::settings::Settings) -> Self {
        let modes = Self {
            blink: EffectMode::parse(&settings.effects.auto_blink),
            eye_close_raw: settings.tracking.eye_close_raw,
            debug: settings.debug,
        };
        crate::diag!(
            "{} blink {}",
            crate::logging::tag::EFFECT,
            modes.blink.label()
        );
        modes
    }

    #[cfg(test)]
    pub(crate) fn headless(blink: EffectMode) -> Self {
        Self {
            blink,
            eye_close_raw: 0.10,
            debug: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn off() -> Self {
        Self::headless(EffectMode::Off)
    }

    #[cfg(test)]
    pub(crate) fn auto() -> Self {
        Self::headless(EffectMode::Auto)
    }

    pub(crate) fn blink_weight(self, driven_weight: f32) -> f32 {
        self.blink.weight()
            * if self.blink.suppresses_tracking() {
                driven_weight
            } else {
                1.0
            }
    }

    pub(crate) fn eye_close_raw(self) -> f32 {
        self.eye_close_raw
    }

    pub(crate) fn debug(self) -> bool {
        self.debug
    }
}

type DebugValues = ([bool; 2], f32, f32, [f32; 2], [f32; 4]);

/// Compare at the printed precision so a still scene stops logging.
fn values_changed(last: &DebugValues, now: &DebugValues) -> bool {
    let (last_eyes, last_blink, last_weight, last_final, last_head) = *last;
    let (eyes, blink_factor, eye_weight, final_eyes, head_weights) = *now;
    last_eyes != eyes
        || (blink_factor - last_blink).abs() >= 0.001
        || (eye_weight - last_weight).abs() >= 0.001
        || final_eyes
            .iter()
            .zip(last_final)
            .any(|(now, last)| (now - last).abs() >= 0.001)
        || head_weights
            .iter()
            .zip(last_head)
            .any(|(now, last)| (now - last).abs() >= 0.01)
}

#[derive(Debug, Default)]
pub(crate) struct EffectDebug {
    elapsed: f32,
    last_log: f32,
    invalid_eyes_for: f32,
    warned: bool,
    last_shown: Option<DebugValues>,
}

impl EffectDebug {
    pub(crate) fn tick(
        &mut self,
        dt: f32,
        modes: EffectModes,
        eyes: [bool; 2],
        values: impl FnOnce() -> (f32, f32, [f32; 2], [f32; 4]),
    ) {
        self.elapsed += dt;
        if eyes.iter().any(|&valid| !valid) {
            self.invalid_eyes_for += dt;
        } else {
            self.invalid_eyes_for = 0.0;
        }
        if !self.warned && self.invalid_eyes_for > 2.0 && eyes.iter().any(|&valid| !valid) {
            crate::diag!(
                "tracking: eye channels invalid while tracking is active; animation may look like it overrides your eyes"
            );
            self.warned = true;
        }
        if modes.debug() && self.elapsed - self.last_log >= 0.5 {
            self.last_log = self.elapsed;
            let (blink_factor, eye_weight, final_eyes, head_weights) = values();
            let shown = (eyes, blink_factor, eye_weight, final_eyes, head_weights);
            let changed = match &self.last_shown {
                None => true,
                Some(last) => values_changed(last, &shown),
            };
            if changed {
                self.last_shown = Some(shown);
                crate::diag!(
                    "effects: eyes={}/{}={} blink={:.3} weight={:.3} final={:.3}/{:.3} head={:.2}/{:.2}/{:.2}/{:.2}",
                    eyes[0],
                    eyes[1],
                    eyes.iter().all(|&valid| valid),
                    blink_factor,
                    eye_weight,
                    final_eyes[0],
                    final_eyes[1],
                    head_weights[0],
                    head_weights[1],
                    head_weights[2],
                    head_weights[3],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
