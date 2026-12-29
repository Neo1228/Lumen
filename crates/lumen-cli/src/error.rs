//! CLI error with a stable kind and the exact `error: <code>: <message>` text.

use std::fmt;
use std::ops::Deref;

/// Classifies a CLI failure for exit codes and JSON output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliErrorKind {
    /// Bad flag, missing argument or unknown command (`exit 1`).
    Usage,
    /// Missing file or worktree (`exit 1`).
    NotFound,
    /// Path outside the workspace (`exit 1`).
    PermissionDenied,
    /// Bounded read exceeded its limit (`exit 1`).
    TooLarge,
    /// Filesystem or process I/O failed (`exit 1`).
    Io,
    /// A git command failed (`exit 1`).
    GitFailed,
    /// A destination already exists (`exit 1`).
    AlreadyExists,
    /// A plugin manifest or folder failed validation (`exit 2` under `plugin`).
    PluginInvalid,
    /// A plugin action needs explicit human approval (`exit 3` under `plugin`).
    ApprovalRequired,
    /// The approval a plugin action relies on is stale (`exit 3` under `plugin`).
    ApprovalStale,
    /// A service or runtime for this profile is already running (`exit 3`).
    AlreadyRunning,
    /// Anything else (`exit 1`).
    Other,
}

/// One CLI failure. `Display` is the error text (`error: <code>: <message>`).
#[derive(Clone, Debug)]
pub struct CliError {
    kind: CliErrorKind,
    text: String,
    /// Structured recovery data carried through to `--json` (`validFlags`, `suggestions`, `nextSteps`).
    data: Option<serde_json::Value>,
}

impl PartialEq for CliError {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for CliError {}

impl CliError {
    /// Build from text and classify by its existing prefix.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let kind = classify(&text);
        Self {
            kind,
            text,
            data: None,
        }
    }

    /// `error: invalid_argument: <message>`; exit code 2.
    pub fn invalid_argument(message: impl fmt::Display) -> Self {
        Self::kinded(
            CliErrorKind::Usage,
            format!("error: invalid_argument: {message}"),
        )
    }

    /// `error: git_failed: <message>`; exit code 1.
    pub fn git_failed(message: impl fmt::Display) -> Self {
        Self::kinded(
            CliErrorKind::GitFailed,
            format!("error: git_failed: {message}"),
        )
    }

    /// A coded error such as `error: not_found: <message>`.
    pub fn coded(code: &str, message: impl fmt::Display) -> Self {
        let kind = match code {
            "invalid_argument" => CliErrorKind::Usage,
            "git_failed" => CliErrorKind::GitFailed,
            "not_found" => CliErrorKind::NotFound,
            "permission_denied" => CliErrorKind::PermissionDenied,
            "too_large" => CliErrorKind::TooLarge,
            "io" => CliErrorKind::Io,
            "already_exists" => CliErrorKind::AlreadyExists,
            "plugin_invalid" => CliErrorKind::PluginInvalid,
            "approval_required" => CliErrorKind::ApprovalRequired,
            "approval_stale" => CliErrorKind::ApprovalStale,
            "already_running" => CliErrorKind::AlreadyRunning,
            _ => CliErrorKind::Other,
        };
        Self::kinded(kind, format!("error: {code}: {message}"))
    }

    /// A plugin-specific failure with the reference contract code.
    pub fn plugin_invalid(message: impl fmt::Display) -> Self {
        Self::coded("plugin_invalid", message).with_kind(CliErrorKind::PluginInvalid)
    }

    /// A plugin action that needs explicit approval.
    pub fn approval_required(message: impl fmt::Display) -> Self {
        Self::coded("approval_required", message).with_kind(CliErrorKind::ApprovalRequired)
    }

    /// A stored approval that no longer matches the plugin.
    pub fn approval_stale(message: impl fmt::Display) -> Self {
        Self::coded("approval_stale", message).with_kind(CliErrorKind::ApprovalStale)
    }

    /// Another serve/desktop instance already owns this data directory.
    pub(crate) fn already_running(message: impl fmt::Display) -> Self {
        Self::coded("already_running", message).with_kind(CliErrorKind::AlreadyRunning)
    }

    fn kinded(kind: CliErrorKind, text: String) -> Self {
        Self {
            kind,
            text,
            data: None,
        }
    }

    /// Attach structured data for the JSON error envelope and the human next-step lines.
    #[must_use]
    pub fn with_data(mut self, data: serde_json::Value) -> Self {
        self.data = Some(data);
        self
    }

    /// Structured data, when the failure carries recovery details.
    #[must_use]
    pub fn data(&self) -> Option<&serde_json::Value> {
        self.data.as_ref()
    }

    /// Machine code parsed from `error: <code>: <message>` (`runtime_error` when absent).
    #[must_use]
    pub fn code(&self) -> &str {
        let body = self.text.strip_prefix("error: ").unwrap_or(&self.text);
        match body.split_once(": ") {
            Some((code, _))
                if !code.is_empty()
                    && code
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') =>
            {
                code
            }
            _ => "runtime_error",
        }
    }

    /// Human message without the `error: <code>: ` prefix.
    #[must_use]
    pub fn message(&self) -> &str {
        let body = self.text.strip_prefix("error: ").unwrap_or(&self.text);
        match body.split_once(": ") {
            Some((code, rest))
                if !code.is_empty()
                    && code
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') =>
            {
                rest
            }
            _ => body,
        }
    }

    /// Text printed without `--json`: the message plus one `Next step:` line per recovery step.
    #[must_use]
    pub fn human_text(&self) -> String {
        let mut out = self.message().to_owned();
        if let Some(steps) = self
            .data
            .as_ref()
            .and_then(|data| data.get("nextSteps"))
            .and_then(serde_json::Value::as_array)
        {
            for step in steps.iter().filter_map(serde_json::Value::as_str) {
                out.push_str("\nNext step: ");
                out.push_str(step);
            }
        }
        out
    }

    const fn with_kind(mut self, kind: CliErrorKind) -> Self {
        self.kind = kind;
        self
    }

    /// Process exit code for this error: failures exit 1; `plugin` keeps its documented
    /// contract codes 2 (`plugin_invalid`) and 3 (`approval_required`, `approval_stale`).
    pub const fn exit_code(&self) -> i32 {
        match self.kind {
            CliErrorKind::PluginInvalid => 2,
            CliErrorKind::ApprovalRequired
            | CliErrorKind::ApprovalStale
            | CliErrorKind::AlreadyRunning => 3,
            _ => 1,
        }
    }

    /// Error kind for programmatic handling.
    pub const fn kind(&self) -> CliErrorKind {
        self.kind
    }

    /// Rendered text (the same as `Display`).
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

fn classify(text: &str) -> CliErrorKind {
    for (prefix, kind) in [
        ("error: invalid_argument: ", CliErrorKind::Usage),
        ("error: git_failed: ", CliErrorKind::GitFailed),
        ("error: not_found: ", CliErrorKind::NotFound),
        ("error: permission_denied: ", CliErrorKind::PermissionDenied),
        ("error: too_large: ", CliErrorKind::TooLarge),
        ("error: io: ", CliErrorKind::Io),
        ("error: already_exists: ", CliErrorKind::AlreadyExists),
        ("error: plugin_invalid: ", CliErrorKind::PluginInvalid),
        ("error: approval_required: ", CliErrorKind::ApprovalRequired),
        ("error: approval_stale: ", CliErrorKind::ApprovalStale),
        ("error: already_running: ", CliErrorKind::AlreadyRunning),
        ("usage: ", CliErrorKind::Usage),
        ("unknown command", CliErrorKind::Usage),
    ] {
        if text.starts_with(prefix) {
            return kind;
        }
    }
    CliErrorKind::Other
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for CliError {}

impl Deref for CliError {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.text
    }
}

impl AsRef<str> for CliError {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl From<String> for CliError {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<CliError> for String {
    fn from(err: CliError) -> Self {
        err.text
    }
}

impl From<&str> for CliError {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl PartialEq<str> for CliError {
    fn eq(&self, other: &str) -> bool {
        self.text == other
    }
}

impl PartialEq<&str> for CliError {
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

impl PartialEq<String> for CliError {
    fn eq(&self, other: &String) -> bool {
        self.text == *other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_classify_exit_codes_and_keep_text() {
        let usage = CliError::invalid_argument("unknown flag '--x'");
        assert_eq!(usage.exit_code(), 1);
        assert_eq!(usage.kind(), CliErrorKind::Usage);
        assert_eq!(
            usage.to_string(),
            "error: invalid_argument: unknown flag '--x'"
        );
        assert_eq!(
            usage.to_string(),
            "error: invalid_argument: unknown flag '--x'"
        );

        let missing = CliError::coded("not_found", "no worktree named 'x'");
        assert_eq!(missing.exit_code(), 1);
        assert_eq!(CliError::plugin_invalid("bad").exit_code(), 2);
        assert_eq!(CliError::approval_required("ask").exit_code(), 3);
        assert_eq!(CliError::approval_stale("stale").exit_code(), 3);
        assert_eq!(missing.kind(), CliErrorKind::NotFound);
        assert!(missing.starts_with("error: not_found:"));

        let parsed: CliError = "unknown command 'bogus'. Try: lumen help".to_owned().into();
        assert_eq!(parsed.exit_code(), 1);
        let runtime: CliError = "workspace is not a directory: /nope".to_owned().into();
        assert_eq!(runtime.exit_code(), 1);
    }
}
