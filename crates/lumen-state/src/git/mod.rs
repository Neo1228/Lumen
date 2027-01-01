//! Git, worktree and review commands.

use std::time::Duration;

use crate::State;

pub(crate) mod agent_review;
mod commands;
mod diff_actions;
pub(crate) use scm::ops::create_request;
mod notes;
mod review;
mod scm;
pub(crate) mod secrets;
mod worktree;

pub use notes::ReviewNotes;
/// The commit message inside an agent reply (shared with the pull request description).
pub(crate) use scm::ai::commit_message_from_reply;
pub use scm::{
    ChangeScope, InspectorTab, NoticeKind, OperationKind, OperationStep, PrimaryKind, ROW_H,
    SECTION_H, ScmAction, ScmBusy, ScmConfirm, ScmDepth, ScmField, ScmLoad, ScmMenu, ScmMenuItem,
    ScmNotice, ScmPrimary, ScmRow, ScmState, ScopeFiles,
};
pub use secrets::{SecretStop, StopKind};

use lumen_git::{GitError, git_command, run_git_in, run_shell_in};

#[cfg(all(test, unix))]
pub(super) use lumen_workspace::worktree::copy_includes as copy_worktree_includes;

/// Bound for git and worktree helper commands run in the workspace.
pub(crate) const WORKSPACE_SHELL_TIMEOUT: Duration = Duration::from_secs(30);

impl State {
    /// Run `git <args>` in the workspace off the UI thread, then `done` with its output.
    pub(super) fn git_task(
        &mut self,
        args: &[&str],
        done: impl FnOnce(&mut State, Result<String, GitError>) + 'static,
    ) {
        let words: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let (cwd, timeout) = (self.ws.cwd.clone(), self.ws.shell_timeout);
        let work = move || {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            run_git_in(&cwd, &words, timeout)
        };
        self.spawn_task(git_command(args), work, done);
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
