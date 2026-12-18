//! A git branch name that is safe to hand to `git` and to build paths from.
//!
//! One validator for every entry point (`/worktree new`, `lumen worktree create`): parse once,
//! then pass the typed value on. The rules are git's `check-ref-format` ones that matter for a
//! branch, plus the option-injection guard (`-` prefix) and a length cap.

use std::fmt;

/// Longest accepted branch name in bytes.
pub const MAX_BRANCH_NAME_BYTES: usize = 200;

/// A validated branch name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BranchName(String);

/// Why a string is not a [`BranchName`]. `Display` is the user-facing reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchNameError {
    /// Empty, or longer than [`MAX_BRANCH_NAME_BYTES`].
    EmptyOrTooLong,
    /// Starts with `-`: `git` would read it as an option.
    LeadingDash,
    /// Contains whitespace or a control character.
    WhitespaceOrControl,
    /// Not a valid git ref (`..`, `@{`, `//`, edge `/`, a component starting with `.`, ending
    /// in `.` or `.lock`, `@` alone, or one of `~ ^ : ? * [ \`).
    InvalidRef,
}

impl fmt::Display for BranchNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyOrTooLong => "branch name is empty or too long",
            Self::LeadingDash => "branch name must not start with '-'",
            Self::WhitespaceOrControl => {
                "branch name must not contain whitespace or control characters"
            }
            Self::InvalidRef => "branch name is not a valid git ref",
        })
    }
}

impl std::error::Error for BranchNameError {}

impl BranchName {
    /// Validate `raw`; the name is kept verbatim (no trimming).
    pub fn parse(raw: &str) -> Result<Self, BranchNameError> {
        if raw.is_empty() || raw.len() > MAX_BRANCH_NAME_BYTES {
            return Err(BranchNameError::EmptyOrTooLong);
        }
        if raw.starts_with('-') {
            return Err(BranchNameError::LeadingDash);
        }
        if raw.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
            return Err(BranchNameError::WhitespaceOrControl);
        }
        let forbidden_char = |ch: char| matches!(ch, '~' | '^' | ':' | '?' | '*' | '[' | '\\');
        let bad_component = |part: &str| part.starts_with('.') || part.ends_with(".lock");
        if raw.contains("..")
            || raw.contains("@{")
            || raw.contains("//")
            || raw.starts_with('/')
            || raw.ends_with('/')
            || raw.ends_with('.')
            || raw == "@"
            || raw.chars().any(forbidden_char)
            || raw.split('/').any(bad_component)
        {
            return Err(BranchNameError::InvalidRef);
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BranchName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for BranchName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::str::FromStr for BranchName {
    type Err = BranchNameError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::parse(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_names() {
        for name in [
            "main",
            "feature/login",
            "fix-123",
            "user/jane/topic_a",
            "release-1.2.3",
            "wip@home",
            "ünï",
        ] {
            assert_eq!(
                BranchName::parse(name).as_ref().map(BranchName::as_str),
                Ok(name)
            );
        }
    }

    #[test]
    fn rejects_what_either_old_validator_rejected() {
        use BranchNameError::*;
        for (name, why) in [
            ("", EmptyOrTooLong),
            ("-x", LeadingDash),
            ("--upload-pack=evil", LeadingDash),
            ("a b", WhitespaceOrControl),
            ("a\tb", WhitespaceOrControl),
            ("a\u{7}b", WhitespaceOrControl),
            ("a..b", InvalidRef),
            ("a@{1}", InvalidRef),
            ("a//b", InvalidRef),
            ("/a", InvalidRef),
            ("a/", InvalidRef),
            (".hidden", InvalidRef),
        ] {
            assert_eq!(BranchName::parse(name), Err(why), "{name:?}");
        }
        let long = "a".repeat(MAX_BRANCH_NAME_BYTES + 1);
        assert_eq!(BranchName::parse(&long), Err(EmptyOrTooLong));
        let longest = "a".repeat(MAX_BRANCH_NAME_BYTES);
        assert!(BranchName::parse(&longest).is_ok());
    }

    #[test]
    fn rejects_the_check_ref_format_rules_neither_validator_had() {
        for name in [
            "a:b",
            "a~1",
            "a^",
            "a?",
            "a*",
            "a[0]",
            "a\\b",
            "topic.",
            "topic.lock",
            "a/.b",
            "a/b.lock/c",
            "@",
        ] {
            assert_eq!(
                BranchName::parse(name),
                Err(BranchNameError::InvalidRef),
                "{name:?}"
            );
        }
    }

    #[test]
    fn messages_are_the_ones_users_saw() {
        assert_eq!(
            BranchNameError::LeadingDash.to_string(),
            "branch name must not start with '-'"
        );
        assert_eq!(
            BranchNameError::InvalidRef.to_string(),
            "branch name is not a valid git ref"
        );
    }

    #[test]
    fn displays_and_parses_back() {
        let parsed = "feature/x".parse::<BranchName>();
        assert_eq!(
            parsed.as_ref().map(ToString::to_string),
            Ok("feature/x".to_owned())
        );
        assert_eq!(parsed.as_ref().map(BranchName::as_str), Ok("feature/x"));
    }
}
