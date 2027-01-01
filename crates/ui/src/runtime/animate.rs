use crate::el::El;
use crate::geometry::{Motion, Position};
use crate::runtime::animate_spec::SCROLLBAR_IDLE;
use crate::runtime::spring::spring_step;
use crate::runtime::{MotionTrack, Runtime};
use std::collections::HashMap;

/// Distance (px) and velocity (px/s) below which a spring counts as at rest.
const REST_DISTANCE_PX: f32 = 0.01;
const REST_VELOCITY_PX_S: f32 = 0.1;

impl<S: 'static> Runtime<S> {
    /// Whether any spring motion is still moving; a host keeps requesting frames while true.
    pub fn animating(&self) -> bool {
        self.fades.active()
            || self.fill_fades.active()
            || self.turns.active()
            || self.pulsing()
            || self.spinning_smooth()
            || self.entering()
            || self.shimmering()
            || self.sweeping()
            || self.flashing()
            || self.collapsing()
            || self.motions.values().any(|track| {
                let dx = track.x - track.tx;
                let dy = track.y - track.ty;
                dx.abs() > REST_DISTANCE_PX
                    || dy.abs() > REST_DISTANCE_PX
                    || track.vx.abs() > REST_VELOCITY_PX_S
                    || track.vy.abs() > REST_VELOCITY_PX_S
            })
    }

    /// Seconds until something that now holds still changes by itself (an idle scrollbar
    /// starts to fade, a held flash moves on). A host sleeps until then; `None` when nothing
    /// waits. Spinners and carets have [`Runtime::next_step_in`] and `next_blink_in`.
    pub fn next_timed_in(&self) -> Option<f64> {
        [self.next_fade_in(), self.next_flash_in()]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    /// Fade overlay scrollbars out after [`SCROLLBAR_IDLE`] without scroll or pointer activity.
    /// Off by default; windowed hosts turn it on, headless captures keep thumbs visible.
    pub fn set_scrollbar_autohide(&mut self, on: bool) {
        if self.scrollbar_autohide != on {
            self.scrollbar_autohide = on;
            self.scroll_activity = self.time;
            self.dirty = true;
        }
    }

    /// Record scroll or thumb activity now (wakes hidden scrollbars).
    pub(super) fn note_scroll_activity(&mut self) {
        self.scroll_activity = self.time;
    }

    /// Whether overlay thumbs should be visible at the current time.
    pub(super) fn thumbs_wanted(&self) -> bool {
        !self.scrollbar_autohide
            || (self.time - self.scroll_activity) < f64::from(SCROLLBAR_IDLE)
            || self.scroll_drag.is_some()
    }

    /// Seconds until a visible thumb starts to fade. The frame at that time retargets the
    /// fade, and the running fade then asks for frames itself.
    fn next_fade_in(&self) -> Option<f64> {
        let waiting = self.scrollbar_autohide
            && self.scroll_drag.is_none()
            && self
                .scene
                .scrolls
                .iter()
                .any(|region| region.thumb.is_some());
        let left = f64::from(SCROLLBAR_IDLE) - (self.time - self.scroll_activity);
        (waiting && left > 0.0).then_some(left)
    }

    /// Advance the timed fades; true when the scene needs a repaint for them.
    pub(super) fn step_fades(&mut self) -> bool {
        let was_active = self.fades.active();
        let fill_active = self.fill_fades.active() || self.turns.active();
        let mut moved = if self.instant_frame || self.reduce_motion {
            self.fades.settle();
            self.fill_fades.settle();
            self.turns.settle();
            was_active || fill_active
        } else {
            let fades = self.fades.step(self.time);
            let turned = self.turns.step(self.time);
            self.fill_fades.step(self.time) || fades || turned
        };
        // The thumbs' visibility flipped (idle elapsed, or activity): repaint to retarget.
        if self.scrollbar_autohide
            && !self.scene.scrolls.is_empty()
            && (self.fades.target("thumbhide:") > 0.5) == self.thumbs_wanted()
        {
            moved = true;
        }
        moved
    }

    pub(super) fn step_motions(&mut self, dt: f32) -> bool {
        if self.motions.is_empty() || dt <= 0.0 {
            return false;
        }
        if self.reduce_motion {
            let mut snapped = false;
            for track in self.motions.values_mut() {
                if track.x != track.tx || track.y != track.ty || track.vx != 0.0 || track.vy != 0.0
                {
                    track.x = track.tx;
                    track.y = track.ty;
                    track.vx = 0.0;
                    track.vy = 0.0;
                    snapped = true;
                }
            }
            return snapped;
        }
        // Closed-form step: the whole (capped by the caller) interval at once, so a
        // dropped frame costs no accuracy and no stiffness can destabilise it.
        let mut moving = false;
        let mut snapped = false;
        for track in self.motions.values_mut() {
            let dx = track.x - track.tx;
            let dy = track.y - track.ty;
            if dx.abs() <= REST_DISTANCE_PX
                && dy.abs() <= REST_DISTANCE_PX
                && track.vx.abs() <= REST_VELOCITY_PX_S
                && track.vy.abs() <= REST_VELOCITY_PX_S
            {
                if track.x != track.tx || track.y != track.ty || track.vx != 0.0 || track.vy != 0.0
                {
                    track.x = track.tx;
                    track.y = track.ty;
                    track.vx = 0.0;
                    track.vy = 0.0;
                    snapped = true;
                }
                continue;
            }
            moving = true;
            let Motion {
                stiffness, damping, ..
            } = track.motion;
            (track.x, track.vx) = spring_step(track.x, track.vx, track.tx, stiffness, damping, dt);
            (track.y, track.vy) = spring_step(track.y, track.vy, track.ty, stiffness, damping, dt);
        }
        moving || snapped
    }
}

pub(super) fn sync_motion(el: &El, motions: &mut HashMap<String, MotionTrack>, generation: u64) {
    if let (Some(key), Some(motion)) = (&el.key, el.style.motion)
        && let Position::Absolute { x, y } | Position::Backdrop { x, y } = el.style.position
    {
        if let Some(track) = motions.get_mut(&**key) {
            track.motion = motion;
            track.tx = x;
            track.ty = y;
            track.generation = generation;
        } else {
            motions.insert(
                key.to_string(),
                MotionTrack {
                    motion,
                    x,
                    vx: 0.0,
                    y,
                    vy: 0.0,
                    tx: x,
                    ty: y,
                    generation,
                },
            );
        }
    }
}
