//! Typed errors for the MCP client, transports and configuration.

/// Failure from an MCP server, its transport or its configuration.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum McpError {
    /// Server-reported or ad-hoc failure text (legacy Display preserved).
    #[error("{0}")]
    Message(String),
    /// The server answered with JSON-RPC or HTTP protocol we cannot use.
    #[error("{0}")]
    Protocol(String),
    /// A workspace or user configuration file is invalid.
    #[error("{0}")]
    Config(String),
    /// A request exceeded its deadline.
    #[error("{0}")]
    Timeout(String),
    /// The server process exited or could not be started.
    #[error("{0}")]
    Transport(String),
    /// The server answered with a JSON-RPC error.
    #[error("{text}")]
    Rpc {
        code: i64,
        text: String,
        /// Revisions named by an "unsupported protocol version" error.
        supported: Vec<String>,
    },
}

impl McpError {
    /// Categorise by message prefix while keeping the original text.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        if text.starts_with("invalid JSON") || text.starts_with("MCP JSON") {
            Self::Protocol(text)
        } else if text.contains("timed out") || text.starts_with("MCP request timed out") {
            Self::Timeout(text)
        } else if text.starts_with("invalid MCP") || text.starts_with("mcp.json") {
            Self::Config(text)
        } else {
            Self::Message(text)
        }
    }
}

impl McpError {
    fn text(&self) -> &str {
        match self {
            Self::Message(s)
            | Self::Protocol(s)
            | Self::Config(s)
            | Self::Timeout(s)
            | Self::Transport(s) => s,
            Self::Rpc { text, .. } => text,
        }
    }

    /// The same kind of error with its text rewritten (to redact secrets).
    pub(super) fn map_text(mut self, rewrite: impl FnOnce(&str) -> String) -> Self {
        match &mut self {
            Self::Message(s)
            | Self::Protocol(s)
            | Self::Config(s)
            | Self::Timeout(s)
            | Self::Transport(s) => *s = rewrite(s),
            Self::Rpc { text, .. } => *text = rewrite(text),
        }
        self
    }
}

impl Default for McpError {
    fn default() -> Self {
        Self::Message(String::new())
    }
}

impl From<String> for McpError {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<&str> for McpError {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl PartialEq<str> for McpError {
    fn eq(&self, other: &str) -> bool {
        self.text() == other
    }
}

impl PartialEq<&str> for McpError {
    fn eq(&self, other: &&str) -> bool {
        self.text() == *other
    }
}

impl PartialEq<String> for McpError {
    fn eq(&self, other: &String) -> bool {
        self.text() == other
    }
}

impl From<McpError> for String {
    fn from(err: McpError) -> Self {
        err.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_text_and_classifies_common_cases() {
        let err = McpError::new("MCP request timed out after 5s");
        assert!(matches!(err, McpError::Timeout(_)));
        assert_eq!(err.to_string(), "MCP request timed out after 5s");
        let err = McpError::from("invalid JSON response".to_owned());
        assert!(matches!(err, McpError::Protocol(_)));
        assert_eq!(String::from(err), "invalid JSON response");
    }
}
