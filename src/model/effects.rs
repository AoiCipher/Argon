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
                crate::diag!("config: unknown effect mode '{other}'; using auto");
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
    pub(crate) breath: EffectMode,
    eye_close_raw: f32,
    debug: bool,
}

impl EffectModes {
    pub(crate) fn from_settings(settings: &crate::settings::Settings) -> Self {
        let modes = Self {
            blink: EffectMode::parse(&settings.effects.auto_blink),
            breath: EffectMode::parse(&settings.effects.auto_breath),
            eye_close_raw: settings.tracking.eye_close_raw,
            debug: settings.debug,
        };
        crate::diag!(
            "effects: blink={} breath={}",
            modes.blink.label(),
            modes.breath.label()
        );
        modes
    }

    pub(crate) fn headless(blink: EffectMode, breath: EffectMode) -> Self {
        Self {
            blink,
            breath,
            eye_close_raw: 0.10,
            debug: false,
        }
    }

    pub(crate) fn off() -> Self {
        Self::headless(EffectMode::Off, EffectMode::Off)
    }

    pub(crate) fn auto() -> Self {
        Self::headless(EffectMode::Auto, EffectMode::Auto)
    }

    pub(crate) fn blink_weight(self, driven_weight: f32) -> f32 {
        self.blink.weight()
            * if self.blink.suppresses_tracking() {
                driven_weight
            } else {
                1.0
            }
    }

    pub(crate) fn breath_weight(self, driven_weight: f32) -> f32 {
        self.breath.weight()
            * if self.breath.suppresses_tracking() {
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

#[derive(Debug, Default)]
pub(crate) struct EffectDebug {
    elapsed: f32,
    last_log: f32,
    invalid_eyes_for: f32,
    warned: bool,
}

impl EffectDebug {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn tick(
        &mut self,
        dt: f32,
        modes: EffectModes,
        eyes: [bool; 2],
        eye_weight: f32,
        blink_factor: f32,
        final_eyes: [f32; 2],
        head_weights: [f32; 4],
        breath_added: f32,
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
            crate::diag!(
                "effects: eyes={}/{}={} blink={:.3} weight={:.3} final={:.3}/{:.3} head={:.2}/{:.2}/{:.2}/{:.2} breath={:.3}",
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
                breath_added
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_keep_their_weight_and_tracking_rule() {
        assert_eq!(EffectModes::off().blink_weight(0.0), 0.0);
        assert_eq!(EffectModes::auto().blink_weight(0.0), 0.0);
        assert_eq!(EffectModes::auto().blink_weight(0.5), 0.5);
        assert_eq!(
            EffectModes::headless(EffectMode::Always, EffectMode::Off).blink_weight(0.0),
            1.0
        );
        assert_eq!(EffectModes::off().breath_weight(1.0), 0.0);
    }
}
