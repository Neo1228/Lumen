//! Loading pulse: fills marked [`crate::El::pulse`] breathe on the shimmer clock.
//!
//! Like the caret blink, the runtime patches the retained scene: the view and layout do not run.
//! Reduced motion keeps the fills at full opacity.

use super::animate_spec::{SHIMMER_PERIOD, loop_phase};
use crate::geometry::Color;
use crate::runtime::Runtime;

/// Lowest opacity of a pulse (1.0 is the fill as built).
pub(super) const PULSE_FLOOR: f32 = 0.5;

/// Opacity factor of a pulse with offset `phase` (0..1) at loop position `clock` (0..1).
pub(super) fn pulse_factor(clock: f32, phase: f32) -> f32 {
    let turn = (clock + phase).fract() * std::f32::consts::TAU;
    PULSE_FLOOR + (1.0 - PULSE_FLOOR) * (0.5 + 0.5 * turn.cos())
}

fn decode_phase(raw: u8) -> f32 {
    f32::from(raw.saturating_sub(1)) / 254.0
}

impl<S: 'static> Runtime<S> {
    /// A fresh scene was built: remember the pulsing fills as built, then apply the clock.
    pub(super) fn settle_pulse(&mut self) {
        self.pulse_saved.clear();
        for &(index, _) in &self.scene.pulsers {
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
        if self.scene.pulsers.is_empty() || self.reduce_motion {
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
        for (&(index, raw), saved) in self.scene.pulsers.iter().zip(&self.pulse_saved) {
            let factor = if self.reduce_motion {
                1.0
            } else {
                pulse_factor(clock, decode_phase(raw))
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
