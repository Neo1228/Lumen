//! Wall-clock helpers shared by the stores.

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch (`0` if the clock is before it).
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
