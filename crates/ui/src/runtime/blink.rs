//! Caret blink on the real clock, painted by patching the retained scene.
//!
//! Carets are rects marked [`crate::El::blink`] (every focused `El::text_input` marks its own).
//! A flip of the blink phase hides or shows those rects in the built scene: the view is not run
//! and nothing is laid out again. The phase restarts solid whenever a caret moves (an edit, a
//! click, focus arriving), which is also when the view or layout produced a different caret rect.

use crate::geometry::{Color, Rect};
use crate::runtime::Runtime;

/// Caret blink half-period (the platform default is ~530 ms).
pub(super) const BLINK_SECS: f64 = 0.53;

/// Idle time after which the caret stops blinking and stays solid (five full cycles), so a
/// parked window with a focused field goes quiet. Any caret move restarts the cycle.
pub(super) const BLINK_IDLE_SECS: f64 = BLINK_SECS * 10.0;

/// Caret visibility `time` seconds into the blink cycle that started at `since`. Solid once the
/// caret has been idle for [`BLINK_IDLE_SECS`].
pub(super) fn blink_phase(time: f64, since: f64) -> bool {
    let elapsed = (time - since).max(0.0);
    elapsed >= BLINK_IDLE_SECS || ((elapsed / BLINK_SECS) as u64).is_multiple_of(2)
}

/// The retained scene's carets: what the next build is compared with, and the fills to restore.
#[derive(Default)]
pub(super) struct Blinkers {
    /// Time the current blink cycle started.
    since: f64,
    /// An edit or caret move happened since the last frame: restart at that frame's time (the
    /// event itself carries no clock).
    pub(super) restart: bool,
    /// The scene's carets are currently hidden.
    hidden: bool,
    /// Rects of the carets in the scene, in order (a changed list restarts the cycle).
    rects: Vec<Rect>,
    /// Fills of the hidden carets, in the same order.
    saved: Vec<Color>,
}

impl<S: 'static> Runtime<S> {
    /// Seconds until the carets change phase, so a host can sleep until then
    /// (none: no caret is drawn).
    pub fn next_blink_in(&self) -> Option<f64> {
        if self.scene.blinkers.is_empty() || self.reduce_motion {
            return None;
        }
        let elapsed = (self.time - self.blink.since).max(0.0);
        if elapsed >= BLINK_IDLE_SECS {
            return None;
        }
        Some(BLINK_SECS - elapsed % BLINK_SECS)
    }

    /// Start of a frame, after the clock advanced.
    pub(super) fn start_blink_frame(&mut self) {
        if std::mem::take(&mut self.blink.restart) {
            self.blink.since = self.time;
        }
    }

    /// A fresh scene was built: restart the cycle when the carets moved, then apply the phase.
    pub(super) fn settle_blinkers(&mut self) {
        let blink = &mut self.blink;
        let rects = &self.scene.rects;
        let same = blink.rects.len() == self.scene.blinkers.len()
            && self
                .scene
                .blinkers
                .iter()
                .zip(&blink.rects)
                .all(|(&index, rect)| rects.get(index as usize).is_some_and(|r| r.rect == *rect));
        if !same {
            blink.rects.clear();
            blink.rects.extend(
                self.scene
                    .blinkers
                    .iter()
                    .filter_map(|&index| rects.get(index as usize).map(|r| r.rect)),
            );
            blink.since = self.time;
        }
        blink.hidden = false;
        blink.saved.clear();
        self.apply_blink_phase();
    }

    /// Paint-only update: show or hide the carets of the retained scene when the phase flipped.
    /// True when the scene changed.
    pub(super) fn sync_blink(&mut self) -> bool {
        if self.scene.blinkers.is_empty()
            || self.reduce_motion
            || self.apply_blink_phase() == BlinkChange::None
        {
            return false;
        }
        self.render_hash.set(None);
        self.scene_dirty = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        true
    }

    fn apply_blink_phase(&mut self) -> BlinkChange {
        let hide = !self.reduce_motion && !blink_phase(self.time, self.blink.since);
        if hide == self.blink.hidden {
            return BlinkChange::None;
        }
        self.blink.hidden = hide;
        if hide {
            self.blink.saved.clear();
            for &index in &self.scene.blinkers {
                if let Some(rect) = self.scene.rects.get_mut(index as usize) {
                    self.blink
                        .saved
                        .push(std::mem::replace(&mut rect.fill, Color::TRANSPARENT));
                }
            }
            BlinkChange::Hidden
        } else {
            for (&index, fill) in self.scene.blinkers.iter().zip(&self.blink.saved) {
                if let Some(rect) = self.scene.rects.get_mut(index as usize) {
                    rect.fill = *fill;
                }
            }
            self.blink.saved.clear();
            BlinkChange::Shown
        }
    }
}

#[derive(PartialEq, Eq)]
enum BlinkChange {
    None,
    Hidden,
    Shown,
}
