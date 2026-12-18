//! Restart pacing for a language server that keeps crashing: 1 s, 2 s, 4 s ... up to 30 s, at
//! most [`MAX_ATTEMPTS`] restarts until it has stayed up for a while.

use std::time::{Duration, Instant};

const FIRST: Duration = Duration::from_secs(1);
const CAP: Duration = Duration::from_secs(30);
/// Restarts before giving up (until [`Backoff::reset`]).
pub const MAX_ATTEMPTS: u32 = 5;
/// A server that ran this long counts as healthy again.
const HEALTHY: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Default)]
pub struct Backoff {
    attempts: u32,
    due: Option<Instant>,
    started: Option<Instant>,
}

impl Backoff {
    /// The server started at `now`.
    pub fn started(&mut self, now: Instant) {
        self.started = Some(now);
        self.due = None;
    }

    /// The server died at `now`. Returns when to restart it, or `None` when it has crashed too
    /// often. A server that ran for a minute resets the count first.
    pub fn crashed(&mut self, now: Instant) -> Option<Instant> {
        if self
            .started
            .is_some_and(|at| now.saturating_duration_since(at) >= HEALTHY)
        {
            self.attempts = 0;
        }
        self.started = None;
        if self.attempts >= MAX_ATTEMPTS {
            self.due = None;
            return None;
        }
        let delay = FIRST
            .saturating_mul(1 << self.attempts.min(MAX_ATTEMPTS))
            .min(CAP);
        self.attempts += 1;
        let due = now + delay;
        self.due = Some(due);
        Some(due)
    }

    /// The restart is due now (and only once: the schedule is consumed).
    pub fn take_due(&mut self, now: Instant) -> bool {
        match self.due {
            Some(due) if now >= due => {
                self.due = None;
                true
            }
            _ => false,
        }
    }

    pub fn waiting(&self) -> bool {
        self.due.is_some()
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_double_up_to_the_cap_and_stop_after_the_attempt_limit() {
        let t0 = Instant::now();
        let mut backoff = Backoff::default();
        let mut delays = Vec::new();
        for _ in 0..MAX_ATTEMPTS {
            backoff.started(t0);
            let due = backoff.crashed(t0).expect("still allowed");
            delays.push(due - t0);
        }
        assert_eq!(
            delays,
            vec![1, 2, 4, 8, 16]
                .into_iter()
                .map(Duration::from_secs)
                .collect::<Vec<_>>()
        );
        backoff.started(t0);
        assert_eq!(backoff.crashed(t0), None, "gave up");
        assert!(!backoff.waiting());
        backoff.reset();
        assert!(backoff.crashed(t0).is_some());
    }

    #[test]
    fn a_healthy_run_resets_the_count_and_a_due_restart_fires_once() {
        let t0 = Instant::now();
        let mut backoff = Backoff::default();
        backoff.started(t0);
        backoff.crashed(t0);
        backoff.started(t0 + Duration::from_secs(1));
        backoff.crashed(t0 + Duration::from_secs(2));
        assert_eq!(backoff.attempts(), 2);
        backoff.started(t0 + Duration::from_secs(10));
        let later = t0 + Duration::from_secs(100);
        let due = backoff.crashed(later).expect("allowed");
        assert_eq!(
            due - later,
            FIRST,
            "after a minute of health the pacing starts over"
        );
        assert!(!backoff.take_due(later));
        assert!(backoff.take_due(due));
        assert!(!backoff.take_due(due), "consumed");
    }
}
