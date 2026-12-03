use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub(super) fn is_low(fps: u32, threshold: u32, enabled: bool) -> bool {
    enabled && threshold > 0 && fps < threshold
}

/// One gentle pulse per second, used by both FPS readouts.
pub(super) fn warning_intensity() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    let elapsed = START.get_or_init(Instant::now).elapsed().as_secs_f32();
    0.5 + 0.5 * (elapsed * std::f32::consts::TAU).sin()
}

/// Smoothed redraw rate for one preview.
pub(super) struct FpsCounter {
    last: Option<Instant>,
    fps: Option<f32>,
}

impl FpsCounter {
    pub(super) fn new() -> Self {
        Self {
            last: None,
            fps: None,
        }
    }

    /// Returns None until two frames arrive, and after a pause over a second.
    pub(super) fn frame(&mut self, now: Instant) -> Option<u32> {
        let Some(last) = self.last else {
            self.last = Some(now);
            return None;
        };
        let elapsed = now.duration_since(last);
        self.last = Some(now);
        if elapsed > Duration::from_secs(1) {
            self.fps = None;
            return None;
        }
        let seconds = elapsed.as_secs_f32();
        if seconds <= 0.0 {
            return None;
        }
        let instant = 1.0 / seconds;
        let value = self
            .fps
            .map_or(instant, |previous| previous + (instant - previous) * 0.25);
        self.fps = Some(value);
        Some(value.round() as u32)
    }
}

#[cfg(test)]
mod tests;
