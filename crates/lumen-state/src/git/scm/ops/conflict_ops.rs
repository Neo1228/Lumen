//! Whole-file conflict resolutions that need no markers: a file one side deleted and the other
//! changed is kept (`git add`) or removed (`git rm`); an untracked file can be ignored.

use super::{Effect, ScmBusy, paths_step};
use crate::State;
use lumen_git::scm::ScmArea;
use lumen_i18n::{Arg, display_arg, tr_args};

impl State {
    /// What kind of conflict `path` is ("Deleted by us"), when it is one of the listed conflicts.
    pub fn scm_conflict_label(&self, path: &str) -> Option<&'static str> {
        self.scm
            .snapshot
            .as_ref()?
            .entries
            .iter()
            .find(|e| e.area == ScmArea::Conflicts && e.path == path)
            .and_then(|e| e.conflict)
    }

    /// One side deleted the file: the resolution is a choice between keeping and removing it.
    pub fn scm_conflict_is_deletion(&self, path: &str) -> bool {
        matches!(
            self.scm_conflict_label(path),
            Some("Deleted by us" | "Deleted by them" | "Both deleted")
        )
    }

    /// Whether the working tree still has the conflicted file (a deletion resolution may not).
    pub fn scm_conflict_file_exists(&self, path: &str) -> bool {
        self.scm_root().join(path).exists()
    }

    /// Resolve a delete/modify conflict by keeping the file in the working tree.
    pub fn scm_conflict_keep_file(&mut self, path: &str) {
        if !self.scm_conflict_file_exists(path) {
            return;
        }
        let steps = vec![paths_step("Stage", &["add", "-A"], vec![path.to_owned()])];
        let done = tr_args(
            "git.conflict.kept_file",
            &[("path", Arg::Str(&display_arg(&path)))],
        );
        let op = self.scm_op(ScmBusy::Stage, "git add", steps, &done, Effect::None);
        self.scm_queue(op);
        self.scm_close_conflict_of(path);
    }

    /// Leave the conflict view of `path` once its resolution is on its way.
    fn scm_close_conflict_of(&mut self, path: &str) {
        if self.scm.conflict.as_ref().is_some_and(|v| v.path == path) {
            self.close_conflict();
        }
    }

    /// Resolve a delete/modify conflict by accepting the deletion.
    pub fn scm_conflict_keep_deletion(&mut self, path: &str) {
        let steps = vec![paths_step(
            "Remove",
            &["rm", "-q", "-f", "--ignore-unmatch"],
            vec![path.to_owned()],
        )];
        let done = tr_args(
            "git.conflict.kept_deletion",
            &[("path", Arg::Str(&display_arg(&path)))],
        );
        let op = self.scm_op(ScmBusy::Stage, "git rm", steps, &done, Effect::None);
        self.scm_queue(op);
        self.scm_close_conflict_of(path);
    }

    /// Add `path` of an untracked row to the repository's `.gitignore`.
    pub fn scm_add_to_gitignore(&mut self, path: &str, is_dir: bool) {
        let root = self.scm_root();
        let entry = gitignore_line(path, is_dir);
        let message = match append_gitignore(&root, &entry) {
            Ok(true) => tr_args(
                "git.scm.gitignore_added",
                &[("path", Arg::Str(&display_arg(&path)))],
            ),
            Ok(false) => tr_args(
                "git.scm.gitignore_present",
                &[("path", Arg::Str(&display_arg(&path)))],
            ),
            Err(err) => {
                self.status = crate::status::StatusMessage::error(err);
                return;
            }
        };
        self.status = crate::status::StatusMessage::info(message);
        self.scm_refresh_now();
    }
}

/// The anchored ignore pattern of a path: `/dir/` for a folder, `/file` otherwise.
fn gitignore_line(path: &str, is_dir: bool) -> String {
    let trimmed = path.trim_matches('/');
    if is_dir {
        format!("/{trimmed}/")
    } else {
        format!("/{trimmed}")
    }
}

/// Append `line` to `<root>/.gitignore`; `false` when a line already says it.
fn append_gitignore(root: &std::path::Path, line: &str) -> Result<bool, String> {
    let file = root.join(".gitignore");
    let existing = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => {
            return Err(lumen_i18n::tr_with(
                "korean.msg.cannot_read_gitignore",
                &[("err", &err)],
            ));
        }
    };
    let norm = |text: &str| text.trim().trim_matches('/').to_owned();
    let wanted = norm(line);
    if existing.lines().any(|l| norm(l) == wanted) {
        return Ok(false);
    }
    let mut next = existing;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str(line);
    next.push('\n');
    lumen_core::fsutil::write_atomic(&file, next).map_err(|err| {
        lumen_i18n::tr_with("korean.msg.cannot_write_gitignore", &[("err", &err)])
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gitignore_lines_are_anchored_and_not_repeated() {
        assert_eq!(gitignore_line("target/", true), "/target/");
        assert_eq!(gitignore_line("a/b.log", false), "/a/b.log");
        let dir = std::env::temp_dir().join(format!("lumen-ignore-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        assert_eq!(append_gitignore(&dir, "/a.log"), Ok(true));
        assert_eq!(append_gitignore(&dir, "/a.log"), Ok(false));
        assert_eq!(
            std::fs::read_to_string(dir.join(".gitignore"))
                .ok()
                .as_deref(),
            Some("/a.log\n")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
