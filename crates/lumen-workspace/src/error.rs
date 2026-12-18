//! Typed error for workspace services (projects, plugins, hooks, worktrees,
//! search and automation stores); `Display` keeps the legacy message text.

/// Failure from a workspace operation.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WorkspaceError {
    /// Ad-hoc message preserved from the legacy `String` API.
    #[error("{0}")]
    Message(String),
    /// A configuration or manifest value is invalid.
    #[error("{0}")]
    Invalid(String),
    /// A git subprocess failed or timed out.
    #[error("{0}")]
    Git(String),
    /// A named workspace object (project, member, plugin, automation) was not found.
    #[error("{0}")]
    NotFound(String),
    /// A filesystem or serialization failure.
    #[error("{0}")]
    Io(String),
}

impl WorkspaceError {
    fn text(&self) -> &str {
        match self {
            Self::Message(s)
            | Self::Invalid(s)
            | Self::Git(s)
            | Self::NotFound(s)
            | Self::Io(s) => s,
        }
    }
}

impl Default for WorkspaceError {
    fn default() -> Self {
        Self::Message(String::new())
    }
}

impl WorkspaceError {
    /// Classify by message prefix while keeping the exact text.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        if text.starts_with("git ") || text.contains("git ") {
            Self::Git(text)
        } else if text.contains("not found") || text.contains("unknown ") {
            Self::NotFound(text)
        } else if text.contains("failed to") || text.contains("cannot ") {
            Self::Io(text)
        } else if text.contains("must ")
            || text.contains("invalid")
            || text.contains("already exists")
        {
            Self::Invalid(text)
        } else {
            Self::Message(text)
        }
    }
}

impl From<String> for WorkspaceError {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<&str> for WorkspaceError {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl From<WorkspaceError> for String {
    fn from(err: WorkspaceError) -> Self {
        err.to_string()
    }
}

impl PartialEq<str> for WorkspaceError {
    fn eq(&self, other: &str) -> bool {
        self.text() == other
    }
}

impl PartialEq<&str> for WorkspaceError {
    fn eq(&self, other: &&str) -> bool {
        self.text() == *other
    }
}

impl PartialEq<String> for WorkspaceError {
    fn eq(&self, other: &String) -> bool {
        self.text() == other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_text_and_classifies() {
        assert!(matches!(
            WorkspaceError::from("git status failed".to_owned()),
            WorkspaceError::Git(_)
        ));
        assert!(matches!(
            WorkspaceError::from("project not found: x".to_owned()),
            WorkspaceError::NotFound(_)
        ));
        assert_eq!(
            String::from(WorkspaceError::from("boom".to_owned())),
            "boom"
        );
    }
}
