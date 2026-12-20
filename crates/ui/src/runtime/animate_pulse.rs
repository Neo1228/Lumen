//! Loading pulse: fills marked [`crate::El::pulse`] breathe on the shimmer clock.
//!
//! Like the caret blink, the runtime patches the retained scene: the view and layout do not run.
//! Reduced motion keeps the fills at full opacity.

use super::animate_spec::{Easing, SHIMMER_PERIOD, loop_phase};
use crate::geometry::Color;
use crate::runtime::Runtime;

/// Lowest opacity of a pulse (1.0 is the fill as built).
pub(super) const PULSE_FLOOR: f32 = 0.5;

/// Opacity factor of `animate-pulse` with offset `phase` (0..1) at loop position `clock` (0..1):
/// 2 s, `cubic-bezier(0.4, 0, 0.6, 1)`, opacity 1 -> 0.5 at 50% -> 1, the easing applied to each
/// half as CSS applies a keyframe easing to every segment.
pub(super) fn pulse_factor(clock: f32, phase: f32) -> f32 {
    let into = (clock + phase).rem_euclid(1.0);
    let leg = into * 2.0;
    if leg < 1.0 {
        1.0 + (PULSE_FLOOR - 1.0) * Easing::Pulse.apply(leg)
    } else {
        PULSE_FLOOR + (1.0 - PULSE_FLOOR) * Easing::Pulse.apply(leg - 1.0)
    }
}

/// Opacity factor of one worker dock dot: `worker-dock-dot-wave` 2 s, keyframes opacity 0.3 at
/// 0%/50%/100% and 0.9 at 25%, `steps(6, end)` per half-second segment, offset by `phase`.
pub(super) fn wave_pulse_factor(seconds: f64, phase: f32) -> f32 {
    let into = ((seconds / 2.0 - f64::from(phase)).rem_euclid(1.0)) as f32;
    let steps = 6.0_f32;
    let segment = |local: f32| (local * steps).floor().min(steps) / steps;
    if into < 0.25 {
        0.3 + 0.6 * segment(into / 0.25)
    } else if into < 0.5 {
        0.9 - 0.6 * segment((into - 0.25) / 0.25)
    } else {
        0.3
    }
}

/// Steps a second of a stepped pulse (every second ring frame of a 12 Hz spinner).
pub(super) const PULSE_STEPS_PER_SEC: f32 = 6.0;
/// Period of a stepped pulse's triangle, seconds.
pub(super) const STEPPED_PULSE_PERIOD: f32 = 2.0;

/// Opacity factor of a stepped pulse `seconds` into the clock, offset by `phase` (0..1) of its
/// period: full to [`PULSE_FLOOR`] and back, each leg in six steps, each step held (`steps(6, end)`).
pub(super) fn stepped_pulse_factor(seconds: f64, phase: f32) -> f32 {
    let into =
        ((seconds / f64::from(STEPPED_PULSE_PERIOD) + f64::from(phase)).rem_euclid(1.0)) as f32;
    let leg = into * 2.0;
    let (from, to, along) = if leg < 1.0 {
        (1.0, PULSE_FLOOR, leg)
    } else {
        (PULSE_FLOOR, 1.0, leg - 1.0)
    };
    let step = ((along * PULSE_STEPS_PER_SEC).floor() / PULSE_STEPS_PER_SEC).min(1.0);
    from + (to - from) * step
}

fn decode_phase(raw: u8) -> f32 {
    f32::from(raw.saturating_sub(1)) / 254.0
}

impl<S: 'static> Runtime<S> {
    /// A fresh scene was built: remember the pulsing fills as built, then apply the clock.
    pub(super) fn settle_pulse(&mut self) {
        self.pulse_saved.clear();
        for &(index, _) in self
            .scene
            .pulsers
            .iter()
            .chain(&self.scene.step_pulsers)
            .chain(&self.scene.wave_pulsers)
        {
            let fill = self
                .scene
                .rects
                .get(index as usize)
                .map_or(Color::TRANSPARENT, |rect| rect.fill);
            self.pulse_saved.push(fill);
        }
        self.apply_pulse();
    }

    /// Paint-only update between rebuilds. True when the scene changed.
    pub(super) fn sync_pulse(&mut self) -> bool {
        if (self.scene.pulsers.is_empty()
            && self.scene.step_pulsers.is_empty()
            && self.scene.wave_pulsers.is_empty())
            || self.reduce_motion
        {
            return false;
        }
        if !self.apply_pulse() {
            return false;
        }
        self.render_hash.set(None);
        self.scene_dirty = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        true
    }

    fn apply_pulse(&mut self) -> bool {
        let mut changed = false;
        let clock = loop_phase(self.time, SHIMMER_PERIOD, self.reduce_motion);
        let smooth = self.scene.pulsers.len();
        let stepped_end = smooth + self.scene.step_pulsers.len();
        let all = self
            .scene
            .pulsers
            .iter()
            .chain(&self.scene.step_pulsers)
            .chain(&self.scene.wave_pulsers);
        for (n, (&(index, raw), saved)) in all.zip(&self.pulse_saved).enumerate() {
            let factor = if self.reduce_motion {
                if n >= stepped_end { 0.9 } else { 1.0 }
            } else if n < smooth {
                pulse_factor(clock, decode_phase(raw))
            } else if n < stepped_end {
                stepped_pulse_factor(self.time, decode_phase(raw))
            } else {
                wave_pulse_factor(self.time, decode_phase(raw))
            };
            if let Some(rect) = self.scene.rects.get_mut(index as usize) {
                let next = saved.alpha((f32::from(saved.a) * factor).round() as u8);
                changed |= rect.fill != next;
                rect.fill = next;
            }
        }
        changed
    }

    /// Whether any loading pulse is on screen and moving.
    pub(super) fn pulsing(&self) -> bool {
        !self.reduce_motion && !self.scene.pulsers.is_empty()
    }
}
