//! Git, worktree and review commands.

use std::path::Path;
use std::time::Duration;

use crate::State;

mod commands;
mod conflict;
mod diff;
pub(crate) use diff::{ParsedDiff, matched_pairs, unified_diff};
pub(crate) use scm::git_text;
pub(crate) use scm::ops::create_request;
mod notes;
mod review;
mod scm;
mod worktree;

pub use conflict::{
    CONFLICT_HEAD_H, CONFLICT_LINE_H, ConflictBlock, ConflictChoice, ConflictLoad, ConflictRow,
    ConflictView,
};
pub use diff::{
    CompareText, DRAFT_H, DiffFile, DiffLayout, DiffLine, DiffLoad, DiffRow, DiffSource, DiffView,
    DraftAnchor, FOLD_H, HUNK_H, ImageDiff, LINE_H, LineKind, NOTE_H, QUOTE_LINE_H,
};
pub use notes::{NoteSide, ReviewNote, ReviewNotes};
/// The commit message inside an agent reply (shared with the pull request description).
pub(crate) use scm::ai::commit_message_from_reply;
pub use scm::{
    BottomPiece, BranchCompare, BranchEdit, BranchInfo, ChangeScope, CommitDetail, CommitRef,
    CommitRow, DepthConfirm, FailureKind, GraphRow, HistoryLoad, InspectorTab, LANE_COLORS,
    NoticeKind, OperationKind, OperationStep, PrDialog, PrField, PrimaryKind, ROW_H, Recovery,
    RecoveryAction, RefKind, SECTION_H, ScmAction, ScmArea, ScmBusy, ScmConfirm, ScmDepth,
    ScmEntry, ScmField, ScmKind, ScmLoad, ScmMenu, ScmMenuItem, ScmNotice, ScmPrimary, ScmRow,
    ScmSnapshot, ScmState, ScmView, ScopeFiles, StashEntry, TopPiece,
};

pub(crate) use lumen_provider::run_posix_bounded;

#[cfg(all(test, unix))]
pub(super) use lumen_workspace::worktree::copy_includes as copy_worktree_includes;

/// Bound for git and worktree helper commands run in the workspace.
pub(crate) const WORKSPACE_SHELL_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) fn shell_quote(value: &str) -> String {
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

/// Why a git or shell command run for the workspace produced no output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum GitError {
    /// The shell itself could not be started.
    Shell(String),
    /// The command exited non-zero or timed out; the message is its output or exit reason.
    Command(String),
    /// A multi-step operation names the step that failed.
    Step(&'static str, Box<GitError>),
    /// A local file read or write in a git helper failed.
    Local(String),
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Shell(message) | Self::Command(message) | Self::Local(message) => {
                f.write_str(message)
            }
            Self::Step(label, cause) => f.write_str(&crate::i18n::tr_with(
                "korean.msg.failed",
                &[("label", &crate::i18n::tr_source(label)), ("cause", cause)],
            )),
        }
    }
}

impl std::error::Error for GitError {}

/// Run a shell command in `cwd`; stdout and stderr are merged, a failure is the output.
pub(super) fn run_shell_in(
    cwd: &Path,
    command: &str,
    timeout: Duration,
) -> Result<String, GitError> {
    let (code, stdout, stderr) =
        run_posix_bounded(cwd, command, timeout).map_err(GitError::Shell)?;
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
        return Err(GitError::Command(if combined.trim().is_empty() {
            format!(
                "exit {}",
                code.map(|c| c.to_string())
                    .unwrap_or_else(|| "timeout".into())
            )
        } else {
            combined
        }));
    }
    Ok(combined)
}

impl State {
    /// Run `git <args>` in the workspace off the UI thread, then `done` with its output.
    pub(super) fn git_task(
        &mut self,
        args: &[&str],
        done: impl FnOnce(&mut State, Result<String, GitError>) + 'static,
    ) {
        let command = git_command(args);
        self.shell_task(command, done);
    }

    /// Run a shell command in the workspace off the UI thread.
    pub(super) fn shell_task(
        &mut self,
        command: String,
        done: impl FnOnce(&mut State, Result<String, GitError>) + 'static,
    ) {
        let cwd = self.ws.cwd.clone();
        let timeout = self.ws.shell_timeout;
        let label = command.clone();
        self.spawn_task(label, move || run_shell_in(&cwd, &command, timeout), done);
    }
}
