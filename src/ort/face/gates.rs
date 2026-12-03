//! Presence and plausibility gate for published tracking frames. No allocation
//! happens on the per-frame path.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub(crate) struct GateConfig {
    pub acquire: f32,
    pub lose: f32,
    pub grace: Duration,
    pub min_area: f32,
    pub max_area: f32,
    pub min_eye_ratio: f32,
    pub max_eye_ratio: f32,
    pub max_head_deg_per_s: f32,
    pub max_channel_jump: f32,
    pub ride_over: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GateDecision {
    Accept,
    Hold,
    Reject,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct GateStats {
    pub epoch: u64,
    pub accepted: u64,
    pub held: u64,
    pub rejected_frames: u64,
    pub rejected_presence: u64,
    pub rejected_area: u64,
    pub rejected_eye_ratio: u64,
    pub rejected_head_speed: u64,
    pub rejected_channel_jump: u64,
    pub presence_min: f32,
    pub presence_mean: f32,
}

#[derive(Clone, Copy)]
enum RejectReason {
    Presence,
    Area,
    EyeRatio,
    HeadSpeed,
    ChannelJump,
}

#[derive(Debug, Clone)]
pub(crate) struct TrackingGate {
    present: bool,
    losing_since: Option<Instant>,
    last_time: Option<Instant>,
    last_angles: [f32; 3],
    last_channels: [f32; 12],
    rejecting_since: Option<Instant>,
    presence_min: f32,
    presence_sum: f64,
    presence_samples: u64,
    pub epoch: u64,
    pub accepted: u64,
    pub held: u64,
    pub rejected_frames: u64,
    pub rejected_presence: u64,
    pub rejected_area: u64,
    pub rejected_eye_ratio: u64,
    pub rejected_head_speed: u64,
    pub rejected_channel_jump: u64,
}

impl Default for TrackingGate {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackingGate {
    pub(crate) fn new() -> Self {
        Self {
            present: false,
            losing_since: None,
            last_time: None,
            last_angles: [0.0; 3],
            last_channels: [0.0; 12],
            rejecting_since: None,
            presence_min: f32::INFINITY,
            presence_sum: 0.0,
            presence_samples: 0,
            epoch: 0,
            accepted: 0,
            held: 0,
            rejected_frames: 0,
            rejected_presence: 0,
            rejected_area: 0,
            rejected_eye_ratio: 0,
            rejected_head_speed: 0,
            rejected_channel_jump: 0,
        }
    }

    // One flat call keeps the per-frame gate path free of temporary structs.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn evaluate(
        &mut self,
        config: GateConfig,
        now: Instant,
        presence: f32,
        face_area: f32,
        eye_ratio: f32,
        angles: [f32; 3],
        channels: [f32; 12],
    ) -> GateDecision {
        if presence.is_finite() {
            self.presence_min = self.presence_min.min(presence);
            self.presence_sum += f64::from(presence);
            self.presence_samples += 1;
        }

        if !self.present && presence >= config.acquire {
            self.present = true;
            self.losing_since = None;
            self.rejecting_since = None;
            self.epoch += 1;
        } else if self.present && presence < config.lose {
            if self.losing_since.is_none() {
                self.losing_since = Some(now);
            }
            if self
                .losing_since
                .is_some_and(|since| now.saturating_duration_since(since) > config.grace)
            {
                self.present = false;
                self.losing_since = None;
                self.epoch += 1;
                self.reset_history();
            }
        } else if presence >= config.lose {
            self.losing_since = None;
        }

        if !self.present {
            return self.reject(config, now, RejectReason::Presence);
        }
        if !(config.min_area..=config.max_area).contains(&face_area) {
            return self.reject(config, now, RejectReason::Area);
        }
        if !(config.min_eye_ratio..=config.max_eye_ratio).contains(&eye_ratio) {
            return self.reject(config, now, RejectReason::EyeRatio);
        }

        if let Some(last) = self.last_time {
            let dt = now
                .saturating_duration_since(last)
                .as_secs_f32()
                .max(1.0 / 240.0);
            for (index, &angle) in angles.iter().enumerate() {
                let speed = (angle - self.last_angles[index]).abs() / dt;
                if speed > config.max_head_deg_per_s {
                    return self.reject(config, now, RejectReason::HeadSpeed);
                }
            }
            // A slower solve interval means a larger real move between two
            // frames; keep the jump limit per second, not per solve.
            let scale = (dt * 30.0).max(1.0);
            for (index, &channel) in channels.iter().enumerate() {
                let jump = (channel - self.last_channels[index]).abs();
                let limit = if index == 6 || index == 7 || index == 8 {
                    config.max_channel_jump * 60.0
                } else {
                    config.max_channel_jump
                };
                if jump > limit * scale {
                    return self.reject(config, now, RejectReason::ChannelJump);
                }
            }
        }

        self.last_time = Some(now);
        self.last_angles = angles;
        self.last_channels = channels;
        self.rejecting_since = None;
        self.accepted += 1;
        GateDecision::Accept
    }

    pub(crate) fn stats(&self) -> GateStats {
        GateStats {
            epoch: self.epoch,
            accepted: self.accepted,
            held: self.held,
            rejected_frames: self.rejected_frames,
            rejected_presence: self.rejected_presence,
            rejected_area: self.rejected_area,
            rejected_eye_ratio: self.rejected_eye_ratio,
            rejected_head_speed: self.rejected_head_speed,
            rejected_channel_jump: self.rejected_channel_jump,
            presence_min: if self.presence_samples == 0 {
                0.0
            } else {
                self.presence_min
            },
            presence_mean: if self.presence_samples == 0 {
                0.0
            } else {
                (self.presence_sum / self.presence_samples as f64) as f32
            },
        }
    }

    fn reject(&mut self, config: GateConfig, now: Instant, reason: RejectReason) -> GateDecision {
        self.rejected_frames += 1;
        match reason {
            RejectReason::Presence => self.rejected_presence += 1,
            RejectReason::Area => self.rejected_area += 1,
            RejectReason::EyeRatio => self.rejected_eye_ratio += 1,
            RejectReason::HeadSpeed => self.rejected_head_speed += 1,
            RejectReason::ChannelJump => self.rejected_channel_jump += 1,
        }
        let since = *self.rejecting_since.get_or_insert(now);
        if now.saturating_duration_since(since) < config.ride_over {
            self.held += 1;
            GateDecision::Hold
        } else {
            self.present = false;
            self.epoch += 1;
            self.reset_history();
            GateDecision::Reject
        }
    }

    fn reset_history(&mut self) {
        self.last_time = None;
        self.last_angles = [0.0; 3];
        self.last_channels = [0.0; 12];
        self.rejecting_since = None;
    }
}

#[cfg(test)]
mod tests;
