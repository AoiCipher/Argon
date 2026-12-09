use crate::diag;

/// Averaged per-stage wall time, printed every 5 s in debug mode (or while
/// debug.profile=1). The one line is fps and total infer time.
/// shortcut: EMA over frames, not a true 5 s window; fine for A/B comparisons.
pub(super) struct StageTimers {
    inner: Option<StageEma>,
}

struct StageEma {
    last_report: std::time::Instant,
    ema: [f32; 6],
    frames: u32,
    window_frames: u32,
}

impl StageTimers {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            inner: (enabled).then(|| StageEma {
                last_report: std::time::Instant::now(),
                ema: [0.0; 6],
                frames: 0,
                window_frames: 0,
            }),
        }
    }
    pub(super) fn enabled(&self) -> bool {
        self.inner.is_some()
    }
    pub(super) fn record(&mut self, took_ms: [f32; 6]) {
        let Some(s) = &mut self.inner else { return };
        s.frames += 1;
        s.window_frames += 1;
        for (ema, ms) in s.ema.iter_mut().zip(took_ms) {
            *ema = if s.frames == 1 {
                ms
            } else {
                ema.mul_add(0.9, ms * 0.1)
            };
        }
        if s.last_report.elapsed().as_secs_f32() >= 5.0 {
            let secs = s.last_report.elapsed().as_secs_f32();
            diag!(
                "{} {:.0} fps  infer {:.1} ms",
                crate::logging::tag::PERF,
                s.window_frames as f32 / secs,
                s.ema[5]
            );
            s.last_report = std::time::Instant::now();
            s.window_frames = 0;
        }
    }
}
