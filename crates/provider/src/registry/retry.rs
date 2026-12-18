use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::types::ProviderError;

pub(crate) const DEFAULT_MAX_ATTEMPTS_PER_PAIR: usize = 3;
pub(crate) const DEFAULT_RETRY_BASE_MS: u64 = 150;
const MAX_RETRY_DELAY_MS: u64 = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FailureKind {
    Auth,
    Transient,
    Permanent,
    Cancelled,
}

fn parse_http_status(message: &str) -> Option<u16> {
    let rest = message.trim_start().strip_prefix("HTTP ")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u16>().ok()
}

/// Status of the first `HTTP <digits>` in an event message (`API error: HTTP 401: ...` too).
fn message_http_status(message: &str) -> Option<u16> {
    let at = message.find("HTTP ")?;
    parse_http_status(&message[at..])
}

pub(crate) fn is_auth_message(message: &str) -> bool {
    message_http_status(message)
        .is_some_and(|status| classify_http_status(status) == FailureKind::Auth)
}

fn classify_http_status(status: u16) -> FailureKind {
    match status {
        401 | 403 => FailureKind::Auth,
        408 | 425 | 429 => FailureKind::Transient,
        400..=499 => FailureKind::Permanent,
        500..=599 => FailureKind::Transient,
        _ => FailureKind::Permanent,
    }
}

/// Transport errors worth another attempt: everything except failures a retry cannot change.
fn transport_is_transient(err: &ureq::Error) -> bool {
    !matches!(
        err,
        ureq::Error::Http(_)
            | ureq::Error::BadUri(_)
            | ureq::Error::InvalidProxyUrl
            | ureq::Error::TooManyRedirects
            | ureq::Error::RedirectFailed
            | ureq::Error::BodyExceedsLimit(_)
    )
}

pub(crate) fn classify_error(err: &ProviderError) -> FailureKind {
    match err {
        ProviderError::Cancelled => FailureKind::Cancelled,
        ProviderError::Status { status, .. } => classify_http_status(*status),
        ProviderError::Stream {
            status: Some(status),
            ..
        } => classify_http_status(*status),
        ProviderError::Request(err) | ProviderError::ReadBody(err) => {
            if transport_is_transient(err) {
                FailureKind::Transient
            } else {
                FailureKind::Permanent
            }
        }
        ProviderError::StreamRead(_) | ProviderError::Io { .. } => FailureKind::Transient,
        ProviderError::Stream { status: None, .. }
        | ProviderError::Api(_)
        | ProviderError::MissingKey(_)
        | ProviderError::UnknownModel { .. }
        | ProviderError::UnsupportedProvider(_)
        | ProviderError::Json(_)
        | ProviderError::Utf8(_)
        | ProviderError::Parse(_)
        | ProviderError::Other(_) => FailureKind::Permanent,
    }
}

pub(crate) fn retry_delay_ms(retry_index: u32, base_ms: u64) -> u64 {
    let factor = 1u64.checked_shl(retry_index).unwrap_or(u64::MAX);
    base_ms.saturating_mul(factor).min(MAX_RETRY_DELAY_MS)
}

/// Spread a backoff over its upper half (`unit` in `0.0..=1.0`: 0 gives half the delay, 1 the full
/// delay) so clients that failed together do not retry together. The floor of half keeps the exponential
/// growth visible.
pub(crate) fn jittered(delay: Duration, unit: f64) -> Duration {
    delay.mul_f64(0.5 + 0.5 * unit.clamp(0.0, 1.0))
}

/// A cheap uniform `0.0..1.0` from the clock and a per-process hasher seed (no RNG dependency is
/// needed to desynchronise retries).
pub(crate) fn random_unit() -> f64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos()),
    );
    (hasher.finish() >> 11) as f64 / (1u64 << 53) as f64
}

/// Wait before the next attempt: exponential backoff with jitter (`unit`, see [`jittered`]), but never
/// less than the server's `Retry-After` hint (already clamped by the HTTP layer): the server's word is
/// not shortened by jitter.
pub(crate) fn delay_before_retry(
    retry_index: u32,
    base_ms: u64,
    retry_after: Option<Duration>,
    unit: f64,
) -> Duration {
    let backoff = jittered(
        Duration::from_millis(retry_delay_ms(retry_index, base_ms)),
        unit,
    );
    retry_after.map_or(backoff, |hint| hint.max(backoff))
}

pub(crate) fn parse_retry_base_ms(raw: Option<&str>) -> u64 {
    raw.and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_RETRY_BASE_MS)
}

pub(crate) fn sleep_with_cancel(duration: Duration, cancel: &AtomicBool) -> bool {
    let start = Instant::now();
    while start.elapsed() < duration {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let remaining = duration.saturating_sub(start.elapsed());
        std::thread::sleep(remaining.min(Duration::from_millis(25)));
    }
    !cancel.load(Ordering::Relaxed)
}

/// Bounded round-robin plan over credential/base pairs (`index = key * base_count + base`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RetryPlan {
    base_count: usize,
    max_attempts: usize,
    attempts: Vec<usize>,
    disabled_keys: Vec<bool>,
    /// Keys that failed authentication earlier in this session: tried only after every other key.
    demoted_keys: Vec<bool>,
    cursor: usize,
}

impl RetryPlan {
    pub(crate) fn new(key_count: usize, base_count: usize, max_attempts: usize) -> Self {
        Self {
            base_count,
            max_attempts: max_attempts.max(1),
            attempts: vec![0; key_count.saturating_mul(base_count)],
            disabled_keys: vec![false; key_count],
            demoted_keys: vec![false; key_count],
            cursor: 0,
        }
    }

    fn index(&self, key: usize, base: usize) -> Option<usize> {
        (key < self.disabled_keys.len() && base < self.base_count)
            .then(|| key * self.base_count + base)
    }

    /// Start the round-robin at `key` (e.g. the last key that worked).
    pub(crate) fn start_at_key(&mut self, key: usize) {
        if let Some(index) = self.index(key, 0) {
            self.cursor = index;
        }
    }

    /// Try `key` only after every key that has not been demoted (a key known to be rejected).
    pub(crate) fn demote_key(&mut self, key: usize) {
        if let Some(flag) = self.demoted_keys.get_mut(key) {
            *flag = true;
        }
    }

    pub(crate) fn total_capacity(&self) -> usize {
        self.attempts.len().saturating_mul(self.max_attempts)
    }

    pub(crate) fn next_target(&self) -> Option<(usize, usize)> {
        let len = self.attempts.len();
        let pick = |demoted: bool| {
            (0..len)
                .map(|offset| (self.cursor + offset) % len)
                .find(|&index| {
                    let key = index / self.base_count;
                    self.demoted_keys[key] == demoted
                        && !self.disabled_keys[key]
                        && self.attempts[index] < self.max_attempts
                })
        };
        pick(false)
            .or_else(|| pick(true))
            .map(|index| (index / self.base_count, index % self.base_count))
    }

    /// Record a failed attempt. Returns whether another target remains.
    pub(crate) fn advance(&mut self, key: usize, base: usize, kind: FailureKind) -> bool {
        if matches!(kind, FailureKind::Permanent | FailureKind::Cancelled) {
            return false;
        }
        match kind {
            FailureKind::Auth => {
                if let Some(flag) = self.disabled_keys.get_mut(key) {
                    *flag = true;
                }
            }
            _ => {
                if let Some(index) = self.index(key, base) {
                    self.attempts[index] = self.attempts[index].saturating_add(1);
                }
            }
        }
        if let Some(index) = self.index(key, base) {
            self.cursor = (index + 1) % self.attempts.len();
        }
        self.next_target().is_some()
    }

    #[cfg(test)]
    pub(crate) fn attempt_count(&self, key: usize, base: usize) -> usize {
        self.index(key, base)
            .map_or(0, |index| self.attempts[index])
    }
}
