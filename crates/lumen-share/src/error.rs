//! Typed errors for sharing operations.

use thiserror::Error;

/// A sharing operation failed.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum ShareError {
    /// The bundle manifest, archive or a file failed validation.
    #[error("invalid bundle: {0}")]
    Bundle(String),
    /// A bundle or remote download exceeded a size limit.
    #[error("size limit exceeded: {0}")]
    TooLarge(String),
    /// A redaction or path policy rejected the input.
    #[error("unsafe path: {0}")]
    Path(String),
    /// A destination could not publish or revoke.
    #[error("{0}")]
    Destination(String),
    /// Configuration is missing or invalid.
    #[error("configuration: {0}")]
    Config(String),
    /// An import source could not be parsed or trusted.
    #[error("import: {0}")]
    Import(String),
    /// Local store or file I/O failed.
    #[error("io: {0}")]
    Io(String),
}

impl From<std::io::Error> for ShareError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}
