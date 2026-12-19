//! One error type for the platform services.

/// What went wrong in an update, telemetry, crash, IPC or MCP operation.
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    /// A setting or an argument is unusable (bad URL, unknown channel, malformed key).
    #[error("{0}")]
    Config(String),
    /// A network request failed or the server answered with an error status.
    #[error("{0}")]
    Http(String),
    /// A downloaded payload or a manifest failed integrity or signature verification.
    #[error("verification failed: {0}")]
    Verify(String),
    /// Reading or writing a local file failed.
    #[error("{0}")]
    Io(String),
    /// A request was refused: missing or wrong token, or a capability the token lacks.
    #[error("{0}")]
    Denied(String),
    /// A peer sent bytes that are not valid for the protocol.
    #[error("{0}")]
    Protocol(String),
    /// The operation was cancelled by the user.
    #[error("cancelled")]
    Cancelled,
}

impl From<std::io::Error> for PlatformError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl From<serde_json::Error> for PlatformError {
    fn from(err: serde_json::Error) -> Self {
        Self::Protocol(err.to_string())
    }
}

/// Result alias used across the crate.
pub(crate) type Result<T> = std::result::Result<T, PlatformError>;
