use crate::window::WindowState;
use std::time::{Duration, Instant};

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

    /// Wake for the next angle of a stepped spinner: twelve wake-ups a second, not a frame loop.
    fn schedule_step(&mut self) {
        if let Some(wait) = step_wait(self.occluded, self.runtime.next_step_in()) {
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
                && (self.occluded || self.runtime.next_step_in().is_none()) =>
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

    pub(super) fn request_animation_frame(&mut self) {
        if self.occluded {
            if self.is_busy() {
                self.schedule_active_poll();
            } else {
                self.schedule_idle_poll();
            }
        } else {
            self.wake_at = None;
            self.window.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
