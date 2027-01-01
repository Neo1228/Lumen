use crate::window::WindowState;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Least time between two frames that output asks for.
const WAKE_FRAME_GAP: Duration = Duration::from_millis(8);

/// Merges wakes: while one is raised, further ones send nothing.
///
/// The loop lowers it before it reads the queues, so output queued after that sends again and
/// output queued before it is read by that frame. Nothing is lost in between.
pub(super) struct WakeLatch(AtomicBool);

impl WakeLatch {
    pub(super) const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    /// Call `send` unless a wake is already on its way. A failed send does not count.
    pub(super) fn raise(&self, send: impl FnOnce() -> bool) {
        if !self.0.swap(true, Ordering::AcqRel) && !send() {
            self.lower();
        }
    }

    pub(super) fn lower(&self) {
        // A swap, not a store: what producers wrote before raising is visible to the frame.
        self.0.swap(false, Ordering::AcqRel);
    }
}

/// How long a wake must wait for its redraw, `since_frame` after the last one. `None` after a
/// quiet spell, so the first echo of a key draws at once.
pub(super) fn wake_hold(since_frame: Duration) -> Option<Duration> {
    WAKE_FRAME_GAP
        .checked_sub(since_frame)
        .filter(|hold| !hold.is_zero())
}

/// Earliest future wake deadline: keep `existing` when it is still ahead of `now`
/// and earlier than the new `deadline`. A deadline already in the past (an input
/// redraw arrived after the timer fell due, before the event loop woke for it)
/// must not be kept: that would request an immediate extra redraw.
pub(super) fn next_wake(existing: Option<Instant>, now: Instant, delay: Duration) -> Instant {
    const MIN_POLL: Duration = Duration::from_millis(1);
    const MAX_POLL: Duration = Duration::from_secs(3600);
    let deadline = now + delay.clamp(MIN_POLL, MAX_POLL);
    match existing {
        Some(existing) if existing > now && existing < deadline => existing,
        _ => deadline,
    }
}

/// How soon a running animation is stepped again after a redraw that showed nothing new:
/// half a 120 Hz frame, so a visible change is never held back by a whole one.
const ANIMATION_PACE: Duration = Duration::from_millis(4);
/// When the next frame of a running animation is due after a redraw: at once when the redraw
/// presented (the display paces it), else shortly after. A redraw that presents nothing has no
/// vsync to wait for, so asking at once would spin the loop until the picture next changes.
pub(super) fn animation_wait(presented: bool) -> Option<Duration> {
    (!presented).then_some(ANIMATION_PACE)
}

/// Delay until the next caret blink phase flip, or `None` when no caret needs
/// the host to wake: no blinking caret, the window is occluded, or the window is
/// not focused (a background window's caret does not blink, so waking for it is
/// wasted work).
pub(super) fn blink_wait(
    occluded: bool,
    focused: bool,
    next_blink_in: Option<f64>,
) -> Option<Duration> {
    if occluded || !focused {
        return None;
    }
    next_blink_in.map(|seconds| Duration::from_secs_f64(seconds.max(0.001)))
}

/// Delay until the next step of a stepped loop (spinner angle, working pulse), or `None` when no
/// such loop is on screen or the window is occluded (it shows nothing, so it sleeps).
pub(super) fn step_wait(occluded: bool, next_step_in: Option<f64>) -> Option<Duration> {
    if occluded {
        return None;
    }
    next_step_in.map(|seconds| Duration::from_secs_f64(seconds.max(0.001)))
}

impl<S: 'static> WindowState<S> {
    fn schedule_wake(&mut self, delay: Duration) {
        let deadline = next_wake(self.wake_at, Instant::now(), delay);
        self.wake_at = Some(deadline);
    }

    /// Wake for the next caret blink of a focused text input.
    fn schedule_blink(&mut self) {
        let wait = blink_wait(
            self.occluded,
            self.window_focused,
            self.runtime.next_blink_in(),
        );
        if let Some(wait) = wait {
            self.schedule_wake(wait);
        }
    }

    /// Seconds until the scene next changes by itself: a stepped spinner or pulse, an idle
    /// scrollbar starting to fade, a held flash moving on.
    fn next_change_in(&self) -> Option<f64> {
        [self.runtime.next_step_in(), self.runtime.next_timed_in()]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    /// Wake at that change: a few wake-ups a second at most, not a frame loop.
    fn schedule_step(&mut self) {
        if let Some(wait) = step_wait(self.occluded, self.next_change_in()) {
            self.schedule_wake(wait);
        }
    }

    pub(super) fn schedule_idle_poll(&mut self) {
        self.schedule_blink();
        self.schedule_step();
        match self
            .idle_poll
            .and_then(|idle_poll| idle_poll(self.runtime.state()))
        {
            Some(delay) => self.schedule_wake(delay),
            None if self.runtime.next_blink_in().is_none()
                && (self.occluded || self.next_change_in().is_none()) =>
            {
                self.wake_at = None;
            }
            None => {}
        }
    }

    /// Poll at roughly frame rate while background work is pending, honoring
    /// any faster idle_poll deadline. Avoids an unbounded redraw spin when
    /// `busy` is true but no animation is changing the scene.
    pub(super) fn schedule_active_poll(&mut self) {
        let delay = self
            .idle_poll
            .and_then(|idle_poll| idle_poll(self.runtime.state()))
            .map(|delay| delay.clamp(Duration::from_millis(1), Duration::from_millis(16)))
            .unwrap_or(Duration::from_millis(16));
        self.schedule_wake(delay);
        self.schedule_step();
    }

    /// Ask for the next frame of a running animation; `presented` says the last redraw put
    /// one on screen.
    pub(super) fn request_animation_frame(&mut self, presented: bool) {
        if self.occluded {
            if self.is_busy() {
                self.schedule_active_poll();
            } else {
                self.schedule_idle_poll();
            }
        } else {
            self.wake_at = None;
            match animation_wait(presented) {
                Some(wait) => self.schedule_wake(wait),
                None => self.window.request_redraw(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_of_wakes_asks_for_one_frame_until_it_is_drawn() {
        let latch = WakeLatch::new();
        let sent = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..2_500 {
                        latch.raise(|| {
                            sent.fetch_add(1, Ordering::SeqCst);
                            true
                        });
                    }
                });
            }
        });
        assert_eq!(sent.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_wake_while_the_loop_is_about_to_sleep_is_not_lost() {
        let latch = WakeLatch::new();
        let mut sent = 0;
        let mut raise = |latch: &WakeLatch| {
            latch.raise(|| {
                sent += 1;
                true
            });
        };
        raise(&latch);
        // The frame starts, then more output lands before the loop sleeps.
        latch.lower();
        raise(&latch);
        assert_eq!(sent, 2, "the later output has a wake of its own");
    }

    #[test]
    fn a_failed_send_leaves_the_latch_down() {
        let latch = WakeLatch::new();
        latch.raise(|| false);
        let mut sent = false;
        latch.raise(|| {
            sent = true;
            true
        });
        assert!(sent);
    }

    #[test]
    fn only_a_wake_right_after_a_frame_waits() {
        assert_eq!(wake_hold(Duration::from_secs(1)), None);
        assert_eq!(wake_hold(WAKE_FRAME_GAP), None);
        assert_eq!(wake_hold(Duration::ZERO), Some(WAKE_FRAME_GAP));
        assert_eq!(
            wake_hold(Duration::from_millis(3)),
            Some(Duration::from_millis(5))
        );
    }

    #[test]
    fn a_running_effect_that_changed_nothing_is_not_asked_for_at_once() {
        // A fade nobody can see presents no frame, so nothing paces the next request.
        assert_eq!(animation_wait(false), Some(ANIMATION_PACE));
        assert_eq!(
            animation_wait(true),
            None,
            "present already waits for the display"
        );
    }

    #[test]
    fn a_stepped_loop_wakes_the_host_per_step_and_an_occluded_window_sleeps() {
        assert_eq!(step_wait(false, None), None, "nothing stepping: no wake");
        assert_eq!(
            step_wait(false, Some(1.0 / 12.0)),
            Some(Duration::from_secs_f64(1.0 / 12.0))
        );
        assert_eq!(step_wait(true, Some(1.0 / 12.0)), None);
        assert_eq!(
            step_wait(false, Some(0.0)),
            Some(Duration::from_millis(1)),
            "never a busy loop"
        );
    }

    #[test]
    fn the_next_wake_keeps_the_nearer_deadline() {
        let now = Instant::now();
        let soon = next_wake(None, now, Duration::from_millis(83));
        let kept = next_wake(Some(soon), now, Duration::from_millis(530));
        assert_eq!(kept, soon, "a blink later than the step does not delay it");
        let earlier = next_wake(Some(soon), now, Duration::from_millis(10));
        assert!(earlier < soon);
    }
}
