//! Commands that change the repository for the panel: stage, unstage, discard, commit, amend,
//! push, pull, fetch and sync. Each is a list of steps run in order on a worker thread at the top
//! of the working tree; a failed step stops the list and its text is shown as it came from git.

mod conflict_ops;
mod dir_ops;
mod history;
mod pr_dialog;
pub(crate) use pr_dialog::create_request;
mod recovery;

pub use unfinished::{OperationKind, OperationStep};

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::{NoticeKind, ScmBusy, ScmConfirm, ScmNotice, ScmState, remote_timeout};
use crate::State;
use crate::status::StatusMessage;
use lumen_git::GitError;
use lumen_git::scm::git_text;
use lumen_git::scm::{ScmArea, ScmEntry};

mod actions;
mod run;
mod state;
mod unfinished;
mod upstream;
use run::*;
pub(crate) use run::{Effect, OpQueue, ScmOp, Step, StepKind, run_steps};

/// Paths a step passes on the command line before it switches to a pathspec file.
const INLINE_PATHS: usize = 30;

/// What the commit button does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryKind {
    /// Stop the running operation.
    Cancel,
    Commit,
    Amend,
    Stage,
    Push,
    Pull,
    Sync,
    Publish,
}

/// The commit button: what it says, whether it works and why it does not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScmPrimary {
    pub kind: PrimaryKind,
    pub label: String,
    pub disabled: bool,
    pub title: String,
    pub spinning: bool,
}

/// An action of the commit button's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScmAction {
    CommitPush,
    CommitSync,
    Amend,
    Pull,
    Push,
    Sync,
    Fetch,
    ForcePush,
    Stash,
    UndoCommit,
    RebaseBase,
    CreatePr,
    /// Fast-forward the fork on `origin` to `upstream`.
    ForkSync,
    /// `submodule update --init --recursive`.
    UpdateSubmodules,
}

/// One row of the commit menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScmMenuItem {
    pub action: ScmAction,
    pub label: &'static str,
    pub disabled: bool,
    /// Why it is disabled, or what it will move ("2 ahead").
    pub status: Option<String>,
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

impl State {
    // ---- staging ---------------------------------------------------------------------------

    // ---- discarding ------------------------------------------------------------------------

    // ---- commit ----------------------------------------------------------------------------

    // ---- remote ----------------------------------------------------------------------------

    // ---- the commit button -----------------------------------------------------------------
}
