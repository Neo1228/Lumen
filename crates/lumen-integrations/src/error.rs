//! Typed error for the integration modules, with the legacy `"{context}: {cause}"`
//! text preserved in `Display` so CLI and UI messages do not change.

use std::fmt::Display;

/// Failure from a forge, browser, update or codec operation.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum IntegrationsError {
    /// Ad-hoc message (kept as a variant until a more specific kind is needed).
    #[error("{0}")]
    Message(String),
    /// A JSON payload could not be parsed.
    #[error("{0}")]
    Json(String),
    /// A configuration value is missing or invalid.
    #[error("{0}")]
    Config(String),
    /// An HTTP request or response failed.
    #[error("{0}")]
    Http(String),
    /// The host did not accept the credentials (HTTP 401 or a sign-in page): the account has to be
    /// connected again, and retrying does not help.
    #[error("{0}")]
    Rejected(String),
    /// A child command failed, timed out or exceeded its output cap.
    #[error("{0}")]
    Command(String),
    /// A filesystem operation failed.
    #[error("{0}")]
    Io(String),
    /// The wire protocol was violated.
    #[error("{0}")]
    Protocol(String),
}

impl IntegrationsError {
    fn text(&self) -> &str {
        match self {
            Self::Message(s)
            | Self::Json(s)
            | Self::Config(s)
            | Self::Http(s)
            | Self::Rejected(s)
            | Self::Command(s)
            | Self::Io(s)
            | Self::Protocol(s) => s,
        }
    }
}

impl Default for IntegrationsError {
    fn default() -> Self {
        Self::Message(String::new())
    }
}

impl PartialEq<str> for IntegrationsError {
    fn eq(&self, other: &str) -> bool {
        self.text() == other
    }
}

impl PartialEq<&str> for IntegrationsError {
    fn eq(&self, other: &&str) -> bool {
        self.text() == *other
    }
}

impl PartialEq<String> for IntegrationsError {
    fn eq(&self, other: &String) -> bool {
        self.text() == other
    }
}

impl From<String> for IntegrationsError {
    fn from(text: String) -> Self {
        Self::Message(text)
    }
}

impl From<&str> for IntegrationsError {
    fn from(text: &str) -> Self {
        Self::Message(text.to_owned())
    }
}

/// Existing callers keep `Result<_, String>` at the crate boundary; Error → String
/// forwards the exact `Display` text.
impl From<IntegrationsError> for String {
    fn from(err: IntegrationsError) -> Self {
        err.to_string()
    }
}

/// Prefix an error with what was being attempted: `"{what}: {err}"`.
pub(crate) trait ResultExt<T> {
    /// `what` is only rendered on the error path.
    fn ctx(self, what: impl Display) -> Result<T, IntegrationsError>;
}

impl<T, E: Display> ResultExt<T> for Result<T, E> {
    fn ctx(self, what: impl Display) -> Result<T, IntegrationsError> {
        self.map_err(|err| IntegrationsError::Message(format!("{what}: {err}")))
    }
}
