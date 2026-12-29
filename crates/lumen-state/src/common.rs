//! Small helpers shared by the feature modules: path display and identity, git environment
//! cleaning, truncation notices and prefixed status lines.

pub(crate) use lumen_common::paths::same_file;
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
}
