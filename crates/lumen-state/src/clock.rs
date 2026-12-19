//! The time source of the debounce and poll rules (`save_debounce`, `EXTERNAL_SESSION_POLL`).
//!
//! Production reads the monotonic clock. A test freezes it and moves it with [`Clock::advance`], so a
//! rule such as "no write inside the debounce window" is checked without sleeping around it.

use std::cell::Cell;
use std::time::Instant;

#[derive(Default)]
pub(crate) struct Clock {
    /// `Some` once frozen by a test; the time then moves only through [`Clock::advance`].
    frozen: Cell<Option<Instant>>,
}

impl Clock {
    pub(crate) fn now(&self) -> Instant {
        self.frozen.get().unwrap_or_else(Instant::now)
    }

    /// Time since `earlier`, on this clock.
    pub(crate) fn since(&self, earlier: Instant) -> std::time::Duration {
        self.now().saturating_duration_since(earlier)
    }

    /// Stop the clock at the current instant. Tests use it to step rules without sleeping;
    /// scenes use it to pin time-driven animation.
    pub(crate) fn freeze(&self) {
        self.frozen.set(Some(self.now()));
    }

    /// Move a frozen clock forward; does nothing on a running one.
    #[cfg(test)]
    pub(crate) fn advance(&self, by: std::time::Duration) {
        if let Some(now) = self.frozen.get() {
            self.frozen.set(Some(now + by));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_frozen_clock_moves_only_when_advanced() {
        let clock = Clock::default();
        clock.freeze();
        let start = clock.now();
        assert_eq!(clock.since(start), Duration::ZERO);
        clock.advance(Duration::from_secs(3));
        assert_eq!(clock.since(start), Duration::from_secs(3));
    }

    #[test]
    fn a_running_clock_ignores_advance() {
        let clock = Clock::default();
        let start = clock.now();
        clock.advance(Duration::from_secs(3600));
        assert!(clock.since(start) < Duration::from_secs(60));
    }
}
