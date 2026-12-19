//! Small helpers shared by the feature modules: path display and identity, shell quoting,
//! git environment cleaning, truncation notices and prefixed status lines.

use std::path::{Path, PathBuf};

use crate::status::StatusMessage;

/// `path` under `cwd`; an already absolute path stays as it is.
pub(crate) fn absolute_in(cwd: &Path, path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

/// Whether both paths name the same file, following links when the files exist.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    a == b || std::fs::canonicalize(a).is_ok_and(|a| std::fs::canonicalize(b).is_ok_and(|b| a == b))
}

/// Quote one word for a POSIX shell, keeping ordinary path and identifier characters bare.
#[cfg(test)]
pub(crate) fn shell_quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./=:@%+,".contains(c))
    {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// Remove the ambient git location variables so a command reads the repository in its own `cwd`.
#[cfg(test)]
pub(crate) fn clear_git_env(command: &mut std::process::Command) {
    lumen_core::git::clear_location_env(command);
}

/// The notice appended to a truncated list of `hidden` items.
pub(crate) fn more_not_shown(hidden: usize) -> String {
    format!("\n\n… {hidden} more not shown")
}

/// An info status line with a subject prefix (`Subject: detail`).
pub(crate) fn subject_status(subject: &str, detail: impl AsRef<str>) -> StatusMessage {
    StatusMessage::info(crate::i18n::tr_args(
        "state.msg.subject_arg0",
        &[
            (
                "subject",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&subject)),
            ),
            (
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(detail.as_ref()))),
            ),
        ],
    ))
}

/// A prefixed info status with the detail shortened to `max` characters.
pub(crate) fn short_subject_status(subject: &str, detail: &str, max: usize) -> StatusMessage {
    subject_status(subject, crate::util::shorten(detail, max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_resolved_and_compared() {
        assert_eq!(absolute_in(Path::new("/w"), "a/b"), Path::new("/w/a/b"));
        assert_eq!(absolute_in(Path::new("/w"), "/a/b"), Path::new("/a/b"));
        assert!(same_file(Path::new("/tmp"), Path::new("/tmp")));
        assert!(!same_file(Path::new("/tmp"), Path::new("/")));
    }

    #[test]
    fn shell_words_quote_only_when_needed() {
        assert_eq!(shell_quote("plain/path.rs"), "plain/path.rs");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn notices_and_status_lines_keep_their_text() {
        assert_eq!(more_not_shown(3), "\n\n… 3 more not shown");
        assert_eq!(subject_status("Browser", "ready"), "Browser: ready");
        assert_eq!(
            short_subject_status("Browser", "abcdef", 4),
            "Browser: abc…"
        );
    }

    #[test]
    fn git_env_removal_is_built_without_spawning() {
        let mut command = std::process::Command::new("git");
        clear_git_env(&mut command);
        assert!(
            command
                .get_envs()
                .any(|(key, value)| key == "GIT_DIR" && value.is_none()),
            "GIT_DIR should be explicitly removed"
        );
    }
}
