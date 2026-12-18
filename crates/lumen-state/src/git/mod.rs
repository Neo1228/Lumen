//! Git, worktree and review commands.

use std::path::Path;
use std::time::Duration;

use crate::State;

mod commands;
mod conflict;
mod diff;
mod notes;
mod review;
mod scm;
mod worktree;

pub use conflict::{
    CONFLICT_HEAD_H, CONFLICT_LINE_H, ConflictBlock, ConflictChoice, ConflictLoad, ConflictRow,
    ConflictView,
};
pub use diff::{
    DRAFT_H, DiffLayout, DiffLine, DiffLoad, DiffRow, DiffSource, DiffView, DraftAnchor, FOLD_H,
    HUNK_H, LINE_H, LineKind, NOTE_H,
};
pub use notes::{NoteSide, ReviewNote, ReviewNotes};
pub use scm::{
    BranchCompare, InspectorTab, NoticeKind, PrimaryKind, ROW_H, SECTION_H, ScmAction, ScmArea,
    ScmBusy, ScmConfirm, ScmEntry, ScmField, ScmKind, ScmLoad, ScmMenu, ScmMenuItem, ScmNotice,
    ScmPrimary, ScmRow, ScmSnapshot, ScmState,
};

#[cfg(test)]
pub(super) use lumen_workspace::worktree::copy_includes as copy_worktree_includes;

/// Bound for git and worktree helper commands run in the workspace.
pub(crate) const WORKSPACE_SHELL_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn shell_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_owned();
    }
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':' | '@' | '+'))
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn git_command(args: &[&str]) -> String {
    let mut parts = vec!["git".to_owned()];
    parts.extend(args.iter().map(|arg| shell_quote(arg)));
    parts.join(" ")
}

/// Run a shell command in `cwd`; stdout and stderr are merged, a failure is the output.
pub(super) fn run_shell_in(cwd: &Path, command: &str, timeout: Duration) -> Result<String, String> {
    let (code, stdout, stderr) = lumen_provider::run_user_shell_bounded(cwd, command, timeout)?;
    let mut combined = String::new();
    if !stdout.trim().is_empty() {
        combined.push_str(stdout.trim_end());
    }
    if !stderr.trim().is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(stderr.trim_end());
    }
    if code != Some(0) {
        return Err(if combined.trim().is_empty() {
            format!(
                "exit {}",
                code.map(|c| c.to_string())
                    .unwrap_or_else(|| "timeout".into())
            )
        } else {
            combined
        });
    }
    Ok(combined)
}

impl State {
    /// Synchronous git for tests; commands use [`State::git_task`].
    #[cfg(test)]
    pub(super) fn git_output(&self, args: &[&str]) -> Result<String, String> {
        run_shell_in(&self.cwd, &git_command(args), self.shell_timeout)
    }

    /// Run `git <args>` in the workspace off the UI thread, then `done` with its output.
    pub(super) fn git_task(
        &mut self,
        args: &[&str],
        done: impl FnOnce(&mut State, Result<String, String>) + 'static,
    ) {
        let command = git_command(args);
        self.shell_task(command, done);
    }

    /// Run a shell command in the workspace off the UI thread.
    pub(super) fn shell_task(
        &mut self,
        command: String,
        done: impl FnOnce(&mut State, Result<String, String>) + 'static,
    ) {
        let cwd = self.cwd.clone();
        let timeout = self.shell_timeout;
        let label = command.clone();
        self.spawn_task(label, move || run_shell_in(&cwd, &command, timeout), done);
    }
}
