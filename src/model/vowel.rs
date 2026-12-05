//! Five latched vowel mouth shapes. A vowel drives the mouth-open and
//! mouth-form parameters, blended in over a short ramp so the jaw does not snap.

use super::ayagami_host::ParamHost;

/// Time for a newly latched vowel to fully replace the tracked mouth.
pub(crate) const BLEND_MS: f32 = 120.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Vowel {
    A,
    I,
    U,
    E,
    O,
}

impl Vowel {
    pub(crate) const ALL: [Vowel; 5] = [Vowel::A, Vowel::I, Vowel::U, Vowel::E, Vowel::O];

    /// Stable settings/UI key.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Vowel::A => "a",
            Vowel::I => "i",
            Vowel::U => "u",
            Vowel::E => "e",
            Vowel::O => "o",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Vowel::A => "A",
            Vowel::I => "I",
            Vowel::U => "U",
            Vowel::E => "E",
            Vowel::O => "O",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "a" => Some(Vowel::A),
            "i" => Some(Vowel::I),
            "u" => Some(Vowel::U),
            "e" => Some(Vowel::E),
            "o" => Some(Vowel::O),
            _ => None,
        }
    }

    /// `(mouth open, mouth form)` targets for this vowel.
    pub(crate) fn shape(self) -> (f32, f32) {
        match self {
            Vowel::A => (0.85, 0.0),
            Vowel::I => (0.25, 0.8),
            Vowel::U => (0.2, -0.8),
            Vowel::E => (0.5, 0.4),
            Vowel::O => (0.6, -0.6),
        }
    }
}

/// Resolved mouth parameters plus the active latch and its blend progress.
#[derive(Debug, Clone, Default)]
pub(crate) struct MouthShapeState {
    open_uid: Option<u32>,
    form_uid: Option<u32>,
    vowel: Option<Vowel>,
    elapsed_ms: f32,
}

impl MouthShapeState {
    pub(crate) fn new(open_uid: Option<u32>, form_uid: Option<u32>) -> Self {
        Self {
            open_uid,
            form_uid,
            ..Self::default()
        }
    }

    /// False when neither mouth parameter exists on the model.
    pub(crate) fn available(&self) -> bool {
        self.open_uid.is_some() || self.form_uid.is_some()
    }

    pub(crate) fn parse(&mut self, value: &str) {
        self.set(match Vowel::parse(value) {
            Some(vowel) => Some(vowel),
            None if value.eq_ignore_ascii_case("off") => None,
            None => {
                crate::diag!("config: unknown mouth shape '{value}'; using off");
                None
            }
        });
    }

    pub(crate) fn set(&mut self, vowel: Option<Vowel>) {
        if self.vowel != vowel {
            self.vowel = vowel;
            self.elapsed_ms = 0.0;
        }
    }

    /// Blend the latched vowel over whatever tracking wrote this frame. Does
    /// nothing when no vowel is latched.
    pub(crate) fn apply(&mut self, host: &mut ParamHost, dt: f32) {
        let Some(vowel) = self.vowel else {
            return;
        };
        self.elapsed_ms = (self.elapsed_ms + dt.max(0.0) * 1000.0).min(BLEND_MS);
        let weight = self.elapsed_ms / BLEND_MS;
        let (open, form) = vowel.shape();
        if let Some(uid) = self.open_uid
            && let Some(meta) = host.registry().get(uid)
        {
            let (min, max) = (meta.min, meta.max);
            let tracked = host.get(uid);
            let target = open.clamp(min, max);
            let value = tracked.max(target * weight);
            host.set_scratch(uid, value.clamp(min, max));
        }
        if let Some(uid) = self.form_uid
            && let Some(meta) = host.registry().get(uid)
        {
            let (min, max) = (meta.min, meta.max);
            let tracked = host.get(uid);
            let target = form.clamp(min, max);
            let value = tracked + (target - tracked) * weight;
            host.set_scratch(uid, value.clamp(min, max));
        }
    }
}

#[cfg(test)]
mod tests;
