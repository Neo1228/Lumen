//! Environment and HTTP plumbing shared by the Linear and Jira clients.

use std::time::Duration;

pub(super) use crate::http::{finish, is_success};

/// Timeout for Linear/Jira HTTP calls.
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

/// `value` trimmed, or `None` when absent or blank.
pub(super) fn nonempty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub(super) fn env_nonempty(key: &str) -> Option<String> {
    nonempty(std::env::var(key).ok().as_deref())
}

pub(super) fn agent() -> ureq::Agent {
    crate::http::agent(HTTP_TIMEOUT, HTTP_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonempty_trims_and_rejects_blank() {
        assert_eq!(nonempty(None), None);
        assert_eq!(nonempty(Some("")), None);
        assert_eq!(nonempty(Some("   ")), None);
        assert_eq!(nonempty(Some(" tok ")), Some("tok".to_owned()));
    }

    #[test]
    fn success_is_the_2xx_range() {
        assert!(is_success(200) && is_success(299));
        assert!(!is_success(199) && !is_success(300) && !is_success(410));
    }
}
