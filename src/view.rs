//! Pure helpers for zoom and pan of the character view.

pub const MIN_ZOOM: f32 = 0.5;
pub const MAX_ZOOM: f32 = 4.0;
pub const DEFAULT_ZOOM: f32 = 1.0;

/// Model canvas scale at 1x. The transform and the pan clamp share it so the
/// clamp stops where the drawn quad actually ends.
pub const MODEL_MARGIN: f32 = 1.2;

/// Clamp zoom to the allowed range.
pub fn clamp_zoom(zoom: f32) -> f32 {
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

/// Zoom step multiplier for one wheel notch. ~10%.
pub fn wheel_step(delta: f32) -> f32 {
    if delta > 0.0 {
        1.1
    } else if delta < 0.0 {
        1.0 / 1.1
    } else {
        1.0
    }
}

/// Apply a zoom change centred on the cursor (in clip space), returning new zoom and pan.
pub fn apply_zoom(
    current_zoom: f32,
    delta: f32,
    cursor: (f32, f32),
    pan: (f32, f32),
) -> (f32, (f32, f32)) {
    let factor = wheel_step(delta);
    let new_zoom = clamp_zoom(current_zoom * factor);
    let ratio = new_zoom / current_zoom;
    let new_pan = (
        cursor.0 - ratio * (cursor.0 - pan.0),
        cursor.1 - ratio * (cursor.1 - pan.1),
    );
    (new_zoom, clamp_pan(new_pan, new_zoom))
}

/// Apply a pan delta (in clip space) and clamp.
pub fn apply_pan(pan: (f32, f32), delta: (f32, f32), zoom: f32) -> (f32, f32) {
    clamp_pan((pan.0 + delta.0, pan.1 + delta.1), zoom)
}

/// Clamp pan so the character cannot leave the window entirely.
pub fn clamp_pan(pan: (f32, f32), zoom: f32) -> (f32, f32) {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        DEFAULT_ZOOM
    };
    // The quad half-height is MODEL_MARGIN * zoom; add the window half (1.0)
    // so its far edge can reach the opposite edge before the drag stops.
    let limit = 1.0 + MODEL_MARGIN * zoom;
    (pan.0.clamp(-limit, limit), pan.1.clamp(-limit, limit))
}

/// Reset view.
pub fn reset() -> (f32, (f32, f32)) {
    (DEFAULT_ZOOM, (0.0, 0.0))
}

/// Render target size: window physical size * zoom, capped by max render height, stepped.
/// DPI is already included in physical window dimensions.
pub fn target_render_size(
    window_w: u32,
    window_h: u32,
    zoom: f32,
    max_render_height: u32,
) -> (u32, u32) {
    let window_w = window_w.max(1);
    let window_h = window_h.max(1);
    let zoom = if zoom.is_finite() && zoom >= 1.0 {
        zoom
    } else {
        1.0
    };
    if zoom <= 1.0 {
        return (window_w, window_h);
    }
    let max_h = max_render_height.max(window_h);
    let raw_h = ((window_h as f32) * zoom).round().max(window_h as f32);
    let capped_h = raw_h.min(max_h as f32);
    let aspect = window_w as f32 / window_h as f32;
    let mut h = step_size(capped_h.round().max(1.0) as u32, 256).max(1);
    if h > max_h {
        h = (max_h / 256) * 256;
    }
    h = h.max(window_h);
    let mut w = step_size(((h as f32) * aspect).round().max(1.0) as u32, 256).max(1);
    if w < window_w {
        w = window_w;
    }
    (w, h)
}

fn step_size(value: u32, step: u32) -> u32 {
    let step = step.max(1);
    let value = value.max(1);
    value.div_ceil(step) * step
}

/// Debounces render-target size changes. Returns to window size immediately.
#[derive(Debug, Clone)]
pub struct RenderTargetState {
    applied: (u32, u32),
    pending: Option<((u32, u32), std::time::Instant)>,
    debounce: std::time::Duration,
}

impl RenderTargetState {
    pub fn new(debounce_ms: u64, window_w: u32, window_h: u32) -> Self {
        Self {
            applied: (window_w.max(1), window_h.max(1)),
            pending: None,
            debounce: std::time::Duration::from_millis(debounce_ms),
        }
    }

    pub fn applied(&self) -> (u32, u32) {
        self.applied
    }

    pub fn set_debounce_ms(&mut self, debounce_ms: u64) {
        self.debounce = std::time::Duration::from_millis(debounce_ms);
    }

    /// Update with the desired target size. Returns the size to apply now.
    pub fn update(
        &mut self,
        desired: (u32, u32),
        window: (u32, u32),
        now: std::time::Instant,
    ) -> (u32, u32) {
        let desired = (desired.0.max(1), desired.1.max(1));
        let window = (window.0.max(1), window.1.max(1));
        if desired == self.applied && self.pending.is_none() {
            return self.applied;
        }
        if desired == window {
            self.applied = window;
            self.pending = None;
            return self.applied;
        }
        if desired == self.applied {
            self.pending = None;
            return self.applied;
        }
        match self.pending {
            Some((pending, since)) if pending == desired => {
                if self.debounce.is_zero() || now.saturating_duration_since(since) >= self.debounce
                {
                    self.applied = desired;
                    self.pending = None;
                }
            }
            _ => {
                if self.debounce.is_zero() {
                    self.applied = desired;
                    self.pending = None;
                } else {
                    self.pending = Some((desired, now));
                }
            }
        }
        self.applied
    }
}

#[cfg(test)]
mod tests;
