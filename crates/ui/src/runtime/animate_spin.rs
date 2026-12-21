//! Spinners: icons marked [`crate::El::spin`] turn on one shared clock.
//!
//! Like the caret blink and the loading pulse, the runtime patches the retained scene: the view
//! and the layout do not run. Every spinner reads the same clock, so all of them show the same
//! angle at the same moment. A stepped spinner changes angle a fixed number of times per turn and
//! lets the host sleep between steps ([`Runtime::next_step_in`]); a smooth one needs every frame.
//! Reduced motion holds the start angle.

use super::animate_spec::{SPIN_SMOOTH, SPINNER_PERIOD, loop_phase};
use crate::runtime::Runtime;

/// Angle (radians, clockwise) of a spinner with `steps` angles per turn at loop phase `phase`
/// (0..1). A stepped spinner holds each angle for its whole step (CSS `steps(n, end)`).
pub(super) fn spin_angle(phase: f32, steps: u8) -> f32 {
    let turn = if steps == SPIN_SMOOTH {
        phase
    } else {
        let steps = steps.max(1);
        // Float rounding at the very end of a turn may land on step `steps`: that is step 0.
        let index = (phase * f32::from(steps)).floor() as u32 % u32::from(steps);
        index as f32 / f32::from(steps)
    };
    turn * std::f32::consts::TAU
}

impl<S: 'static> Runtime<S> {
    /// A fresh scene was built: remember the icons' own rotation, then apply the clock.
    pub(super) fn settle_spin(&mut self) {
        self.spin_base.clear();
        for &(index, _) in &self.scene.spinners {
            let base = self
                .scene
                .icons
                .get(index as usize)
                .map_or(0.0, |icon| icon.rotation);
            self.spin_base.push(base);
        }
        self.apply_spin();
    }

    /// Paint-only update between rebuilds. True when the scene changed.
    pub(super) fn sync_spin(&mut self) -> bool {
        if self.scene.spinners.is_empty() || self.reduce_motion || !self.apply_spin() {
            return false;
        }
        self.render_hash.set(None);
        self.scene_dirty = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        true
    }

    fn apply_spin(&mut self) -> bool {
        let phase = loop_phase(self.time, SPINNER_PERIOD, self.reduce_motion);
        let mut changed = false;
        for (&(index, steps), base) in self.scene.spinners.iter().zip(&self.spin_base) {
            let next = base + spin_angle(phase, steps);
            if let Some(icon) = self.scene.icons.get_mut(index as usize) {
                changed |= icon.rotation != next;
                icon.rotation = next;
            }
        }
        changed
    }

    /// A smooth spinner is on screen: the host needs every frame.
    pub(super) fn spinning_smooth(&self) -> bool {
        !self.reduce_motion
            && self
                .scene
                .spinners
                .iter()
                .any(|&(_, steps)| steps == SPIN_SMOOTH)
    }

    /// Seconds until the next change of the fastest stepped loop on screen (a stepped spinner's
    /// angle, a stepped pulse's opacity), so a host can sleep until then (none: no stepped loop is
    /// on screen or motion is reduced).
    pub fn next_step_in(&self) -> Option<f64> {
        if self.reduce_motion {
            return None;
        }
        let spin = self
            .scene
            .spinners
            .iter()
            .filter(|&&(_, steps)| steps != SPIN_SMOOTH)
            .map(|&(_, steps)| steps)
            .max()
            .map(|steps| f64::from(SPINNER_PERIOD) / f64::from(steps.max(1)));
        let pulse = (!self.scene.step_pulsers.is_empty())
            .then(|| f64::from(1.0 / super::animate_pulse::PULSE_STEPS_PER_SEC));
        // The dot wave steps at 1/12 s (six steps per half-second segment, two segments).
        let wave = (!self.scene.wave_pulsers.is_empty()).then(|| 1.0 / 12.0);
        // Three grids: the wake is the nearest boundary of any.
        [spin, pulse, wave]
            .into_iter()
            .flatten()
            .map(|step| (step - self.time.max(0.0) % step).max(0.001))
            .reduce(f64::min)
    }
}
