//! Idle-frame skipping: a scene rebuilt without any painted difference (a
//! hover over nothing, an `on_tick` that dirties every poll, a blinked-off
//! caret that is already off) is not drawn or presented again.

/// Remembers what the last presented frame looked like.
#[derive(Debug, Default)]
pub(super) struct PresentGate {
    last: Option<u64>,
    skipped: u64,
}

impl PresentGate {
    /// Whether a frame with painted-content hash `hash` must be drawn. A
    /// forced frame (resize, scale change, surface loss, occlusion) always is.
    pub(super) fn should_draw(&mut self, hash: u64, force: bool) -> bool {
        if !force && self.last == Some(hash) {
            self.skipped += 1;
            return false;
        }
        true
    }

    /// The frame with `hash` reached the screen.
    pub(super) fn presented(&mut self, hash: u64) {
        self.last = Some(hash);
    }

    /// Frames skipped so far (shown with `LUMEN_WINDOW_DEBUG`).
    pub(super) fn skipped(&self) -> u64 {
        self.skipped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_frames_are_skipped_until_forced_or_changed() {
        let mut gate = PresentGate::default();
        assert!(gate.should_draw(7, false), "nothing presented yet");
        gate.presented(7);
        assert!(!gate.should_draw(7, false));
        assert!(!gate.should_draw(7, false));
        assert_eq!(gate.skipped(), 2);
        assert!(gate.should_draw(7, true), "a forced frame is drawn");
        assert!(gate.should_draw(8, false), "different pixels are drawn");
        gate.presented(8);
        assert!(!gate.should_draw(8, false));
    }

    #[test]
    fn a_frame_that_failed_to_present_is_retried() {
        let mut gate = PresentGate::default();
        gate.presented(1);
        assert!(gate.should_draw(2, false));
        // The present of `2` failed (surface lost): `presented` was never called.
        assert!(gate.should_draw(2, false));
    }
}
