//! Why an orchestration call failed, as a type callers can act on.

use std::path::PathBuf;

/// A failed store or engine operation.
#[derive(Debug)]
pub enum OrchestrationError {
    /// No such run, task, recipient or permission request.
    NotFound(String),
    /// The request itself is wrong.
    Invalid(String),
    /// Another process kept the store lock past the wait.
    Busy(PathBuf),
    /// The disk refused a read or a write.
    Io {
        context: String,
        source: std::io::Error,
    },
    /// The run log cannot take another record.
    Full(String),
    /// The run log cannot be replayed.
    Corrupt(String),
    /// A newer Lumen wrote into the run of this id, so it is read only here.
    Newer(String),
    /// The folder a run works in holds things that run commands and were not reviewed.
    Untrusted(PathBuf),
    /// The caller may not do this.
    Refused(String),
}

impl OrchestrationError {
    /// True when the same call may succeed later without anyone changing anything.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Busy(_) | Self::Io { .. } => true,
            Self::NotFound(_)
            | Self::Invalid(_)
            | Self::Full(_)
            | Self::Corrupt(_)
            | Self::Newer(_)
            | Self::Untrusted(_)
            | Self::Refused(_) => false,
        }
    }

    pub(crate) fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}

impl std::fmt::Display for OrchestrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(text)
            | Self::Invalid(text)
            | Self::Full(text)
            | Self::Corrupt(text)
            | Self::Refused(text) => f.write_str(text),
            Self::Newer(run) => write!(
                f,
                "run '{run}' was written by a newer Lumen and is read only here"
            ),
            Self::Untrusted(folder) => write!(
                f,
                "the folder {} has not been reviewed: review it in Lumen's folder trust screen, \
                 then start or resume the run",
                folder.display()
            ),
            Self::Busy(path) => write!(f, "orchestration store is locked: {}", path.display()),
            Self::Io { context, source } => write!(f, "{context}: {source}"),
        }
    }
}

impl std::error::Error for OrchestrationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Validators of the graph and the plan report plain text: the request was wrong.
impl From<String> for OrchestrationError {
    fn from(text: String) -> Self {
        Self::Invalid(text)
    }
}

impl From<OrchestrationError> for String {
    fn from(err: OrchestrationError) -> Self {
        err.to_string()
    }
}
