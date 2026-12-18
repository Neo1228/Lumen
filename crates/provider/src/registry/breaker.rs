//! Circuit breaker per gateway base URL: after a run of transient failures the base is skipped for a
//! cooldown instead of being hammered, then one trial request decides whether it closes again.
//!
//! States: closed (normal), open (skipped until `open_until`), half-open (cooldown over: the next request
//! is the trial; its success closes the breaker, its failure re-opens it at once).

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub(crate) const DEFAULT_THRESHOLD: u32 = 4;
pub(crate) const DEFAULT_COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
struct BaseState {
    /// Consecutive transient failures.
    failures: u32,
    open_until: Option<Instant>,
}

#[derive(Debug)]
pub(crate) struct Breaker {
    threshold: u32,
    cooldown: Duration,
    bases: Mutex<HashMap<String, BaseState>>,
}

impl Default for Breaker {
    fn default() -> Self {
        Self::new(DEFAULT_THRESHOLD, DEFAULT_COOLDOWN)
    }
}

impl Breaker {
    pub(crate) fn new(threshold: u32, cooldown: Duration) -> Self {
        Self {
            threshold: threshold.max(1),
            cooldown,
            bases: Mutex::new(HashMap::new()),
        }
    }

    /// `Ok` when a request to `base` may go out; `Err(wait)` while the breaker is open.
    pub(crate) fn allow(&self, base: &str, now: Instant) -> Result<(), Duration> {
        let bases = self.bases.lock().unwrap_or_else(PoisonError::into_inner);
        match bases.get(base).and_then(|state| state.open_until) {
            Some(until) if until > now => Err(until - now),
            _ => Ok(()),
        }
    }

    pub(crate) fn record_success(&self, base: &str) {
        let mut bases = self.bases.lock().unwrap_or_else(PoisonError::into_inner);
        bases.remove(base);
    }

    /// Count a transient failure; opens the breaker at the threshold. A failed half-open trial
    /// (the failure count is still at the threshold) re-opens it immediately.
    pub(crate) fn record_failure(&self, base: &str, now: Instant) {
        let mut bases = self.bases.lock().unwrap_or_else(PoisonError::into_inner);
        let state = bases.entry(base.to_string()).or_default();
        state.failures = state.failures.saturating_add(1);
        if state.failures >= self.threshold {
            state.open_until = Some(now + self.cooldown);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_at_the_threshold_blocks_for_the_cooldown_then_allows_one_trial() {
        let breaker = Breaker::new(3, Duration::from_secs(10));
        let t0 = Instant::now();
        for _ in 0..2 {
            breaker.record_failure("a", t0);
            assert_eq!(breaker.allow("a", t0), Ok(()), "closed below the threshold");
        }
        breaker.record_failure("a", t0);
        assert_eq!(breaker.allow("a", t0), Err(Duration::from_secs(10)));
        assert_eq!(
            breaker.allow("a", t0 + Duration::from_secs(9)),
            Err(Duration::from_secs(1))
        );
        assert_eq!(breaker.allow("b", t0), Ok(()), "other bases are unaffected");
        // Cooldown over: half-open. A failed trial re-opens immediately.
        let later = t0 + Duration::from_secs(10);
        assert_eq!(breaker.allow("a", later), Ok(()));
        breaker.record_failure("a", later);
        assert_eq!(breaker.allow("a", later), Err(Duration::from_secs(10)));
        // A successful trial closes it for good and clears the count.
        let after = later + Duration::from_secs(10);
        assert_eq!(breaker.allow("a", after), Ok(()));
        breaker.record_success("a");
        breaker.record_failure("a", after);
        assert_eq!(
            breaker.allow("a", after),
            Ok(()),
            "the count restarted from zero"
        );
    }

    #[test]
    fn a_success_between_failures_keeps_the_breaker_closed() {
        let breaker = Breaker::new(3, Duration::from_secs(5));
        let now = Instant::now();
        for _ in 0..10 {
            breaker.record_failure("a", now);
            breaker.record_failure("a", now);
            breaker.record_success("a");
        }
        assert_eq!(breaker.allow("a", now), Ok(()));
    }
}
