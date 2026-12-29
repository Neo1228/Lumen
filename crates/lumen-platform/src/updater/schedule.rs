//! When to check for updates: an opt-in mode, a check interval, back-off after failures and the
//! adoption delay (a release is offered only once it has been out for N days).

use serde::{Deserialize, Serialize};

/// What the app may do about updates without being asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// No background requests; only "Check for updates" asks the network. The default.
    #[default]
    Off,
    /// Check in the background and show the update pill; the user downloads.
    Notify,
    /// Check and download in the background; installing still needs a click.
    Download,
}

impl Mode {
    /// All modes in picker order.
    pub const ALL: [Self; 3] = [Self::Off, Self::Notify, Self::Download];

    /// Lowercase name used in settings.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Notify => "notify",
            Self::Download => "download",
        }
    }

    /// Parse a mode name.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.as_str() == text.trim().to_ascii_lowercase())
    }
}

/// Adoption delays offered in settings, in days.
pub const DELAYS: [u32; 6] = [0, 1, 3, 7, 14, 30];
/// Seconds between background checks.
pub(crate) const INTERVAL_SECS: u64 = 24 * 60 * 60;
const BACKOFF_BASE: u64 = 60;
const BACKOFF_CAP: u64 = 6 * 60 * 60;

/// Seconds to wait after `failures` consecutive failed checks: 1 min, 2, 4 ... capped at 6 h.
#[must_use]
pub(crate) fn backoff_secs(failures: u32) -> u64 {
    if failures == 0 {
        return 0;
    }
    BACKOFF_BASE
        .saturating_mul(1u64 << (failures - 1).min(20))
        .min(BACKOFF_CAP)
}

/// True when a background check should run now.
#[must_use]
pub fn check_due(mode: Mode, now: u64, last_check: u64, failures: u32) -> bool {
    if mode == Mode::Off {
        return false;
    }
    let wait = if failures == 0 {
        INTERVAL_SECS
    } else {
        backoff_secs(failures)
    };
    now >= last_check.saturating_add(wait)
}

/// True when a release published at `published` has aged past `delay_days`; an unknown
/// publication time is never held back.
#[must_use]
pub fn release_ready(published: Option<u64>, delay_days: u32, now: u64) -> bool {
    published.is_none_or(|at| now >= at.saturating_add(u64::from(delay_days) * 86_400))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_never_checks_and_others_wait_the_interval() {
        assert!(!check_due(Mode::Off, u64::MAX, 0, 0));
        assert!(!check_due(Mode::Notify, 1000 + INTERVAL_SECS - 1, 1000, 0));
        assert!(check_due(Mode::Notify, 1000 + INTERVAL_SECS, 1000, 0));
        assert!(check_due(Mode::Download, 5, 0, 0) == (5 >= INTERVAL_SECS));
    }

    #[test]
    fn failures_back_off_exponentially_to_a_cap() {
        assert_eq!(backoff_secs(0), 0);
        assert_eq!(backoff_secs(1), 60);
        assert_eq!(backoff_secs(2), 120);
        assert_eq!(backoff_secs(4), 480);
        assert_eq!(backoff_secs(50), BACKOFF_CAP);
        assert!(!check_due(Mode::Notify, 100 + 59, 100, 1));
        assert!(check_due(Mode::Notify, 100 + 60, 100, 1));
    }

    #[test]
    fn adoption_delay_holds_young_releases() {
        let day = 86_400;
        assert!(release_ready(Some(1000), 0, 1000));
        assert!(!release_ready(Some(1000), 3, 1000 + 3 * day - 1));
        assert!(release_ready(Some(1000), 3, 1000 + 3 * day));
        assert!(release_ready(None, 30, 0));
        assert_eq!(Mode::parse("Notify"), Some(Mode::Notify));
        assert_eq!(Mode::parse("auto"), None);
    }
}
