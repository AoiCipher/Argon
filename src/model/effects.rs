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

/// Final eye parameter at or below this reads as a collapsed eye. ParamEye*Open
/// sits near 0 when closed, so a tracked eye this low is a defect, not a blink.
const EYE_COLLAPSE_FINAL: f32 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EyesState {
    Idle,
    Tracked,
    Invalid,
}

fn eyes_state(active: bool, eyes: [bool; 2]) -> EyesState {
    if !active {
        EyesState::Idle
    } else if eyes[0] && eyes[1] {
        EyesState::Tracked
    } else {
        EyesState::Invalid
    }
}

fn eye_collapsed(state: EyesState, blinking: bool, final_eyes: [f32; 2]) -> bool {
    state == EyesState::Tracked
        && !blinking
        && (final_eyes[0] <= EYE_COLLAPSE_FINAL || final_eyes[1] <= EYE_COLLAPSE_FINAL)
}

#[derive(Debug, Default)]
pub(crate) struct EffectDebug {
    eyes: Option<EyesState>,
    blink: Option<bool>,
    collapsed: bool,
}

impl EffectDebug {
    pub(crate) fn tick(
        &mut self,
        active: bool,
        eyes: [bool; 2],
        blinking: bool,
        final_eyes: [f32; 2],
    ) {
        let state = eyes_state(active, eyes);
        if self.eyes != Some(state) {
            self.eyes = Some(state);
            match state {
                EyesState::Tracked => crate::diag!(
                    "{} eyes tracked, blink {}",
                    crate::logging::tag::DEBUG_EFFECT,
                    if blinking { "active" } else { "idle" }
                ),
                EyesState::Invalid => crate::diag!(
                    "{} eyes not detected  (tracking active, eye channels invalid)",
                    crate::logging::tag::ERROR_EFFECT
                ),
                EyesState::Idle => {
                    crate::diag!("{} eyes idle (no face)", crate::logging::tag::DEBUG_EFFECT)
                }
            }
        }
        match self.blink {
            None => self.blink = Some(blinking),
            Some(previous) if previous != blinking => {
                self.blink = Some(blinking);
                crate::diag!(
                    "{} blink {}",
                    crate::logging::tag::DEBUG_EFFECT,
                    if blinking { "started" } else { "ended" }
                );
            }
            _ => {}
        }
        if eye_collapsed(state, blinking, final_eyes) {
            if !self.collapsed {
                self.collapsed = true;
                crate::diag!(
                    "{} eye collapsed while tracked  final {:.2}/{:.2}",
                    crate::logging::tag::WARN_EFFECT,
                    final_eyes[0],
                    final_eyes[1]
                );
            }
        } else {
            self.collapsed = false;
        }
    }
}

#[cfg(test)]
mod tests;
