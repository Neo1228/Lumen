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
    nonempty(lumen_common::proc::login_env::var(key).ok().as_deref())
}

pub(super) fn agent() -> ureq::Agent {
    crate::http::agent(HTTP_TIMEOUT, HTTP_TIMEOUT)
}
