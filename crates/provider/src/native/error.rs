//! Typed errors for the native tool runtime.

/// Failure resolving or executing a native tool call.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ToolError {
    /// Ad-hoc message shown to the model or the user.
    #[error("{0}")]
    Message(String),
    /// A path resolution or containment failure.
    #[error("{0}")]
    Path(String),
    /// A tool call denied by policy or user approval.
    #[error("{0}")]
    Denied(String),
    /// Malformed JSON tool arguments.
    #[error("{0}")]
    Json(String),
}

impl ToolError {
    fn text(&self) -> &str {
        match self {
            Self::Message(s) | Self::Path(s) | Self::Denied(s) | Self::Json(s) => s,
        }
    }
}

impl Default for ToolError {
    fn default() -> Self {
        Self::Message(String::new())
    }
}

impl ToolError {
    /// Classify by prefix while preserving the message text.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        if text.starts_with("path ") || text.starts_with("unable to resolve path") {
            Self::Path(text)
        } else if text.contains("denied") || text.contains("not permitted") {
            Self::Denied(text)
        } else if text.starts_with("invalid JSON arguments") {
            Self::Json(text)
        } else {
            Self::Message(text)
        }
    }
}

impl From<String> for ToolError {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<&str> for ToolError {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl PartialEq<str> for ToolError {
    fn eq(&self, other: &str) -> bool {
        self.text() == other
    }
}

impl PartialEq<&str> for ToolError {
    fn eq(&self, other: &&str) -> bool {
        self.text() == *other
    }
}

impl PartialEq<String> for ToolError {
    fn eq(&self, other: &String) -> bool {
        self.text() == other
    }
}

impl From<ToolError> for String {
    fn from(err: ToolError) -> Self {
        err.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_text_and_classifies() {
        assert!(matches!(
            ToolError::from("path is empty".to_owned()),
            ToolError::Path(_)
        ));
        assert!(matches!(
            ToolError::from("write_file denied by user approval".to_owned()),
            ToolError::Denied(_)
        ));
        assert_eq!(ToolError::from("boom".to_owned()).to_string(), "boom");
    }
}
