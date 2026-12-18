//! CLI error with a stable kind and the exact `error: <code>: <message>` text.

use std::fmt;
use std::ops::Deref;

/// Classifies a CLI failure for exit codes and JSON output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliErrorKind {
    /// Bad flag, missing argument or unknown command (`exit 2`).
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
    /// Anything else (`exit 1`).
    Other,
}

/// One CLI failure. `Display` is the legacy text tests assert on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliError {
    kind: CliErrorKind,
    text: String,
}

impl CliError {
    /// Build from text and classify by its existing prefix.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let kind = classify(&text);
        Self { kind, text }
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
            _ => CliErrorKind::Other,
        };
        Self::kinded(kind, format!("error: {code}: {message}"))
    }

    fn kinded(kind: CliErrorKind, text: String) -> Self {
        Self { kind, text }
    }

    /// Process exit code for this error.
    pub const fn exit_code(&self) -> i32 {
        match self.kind {
            CliErrorKind::Usage => 2,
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
        assert_eq!(usage.exit_code(), 2);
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
        assert_eq!(missing.kind(), CliErrorKind::NotFound);
        assert!(missing.starts_with("error: not_found:"));

        let parsed: CliError = "unknown command 'bogus'. Try: lumen help".to_owned().into();
        assert_eq!(parsed.exit_code(), 2);
        let runtime: CliError = "workspace is not a directory: /nope".to_owned().into();
        assert_eq!(runtime.exit_code(), 1);
    }
}
