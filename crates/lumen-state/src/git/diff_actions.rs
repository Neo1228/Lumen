//! Opening a diff, reloading it, switching layout, walking the changes and staging, unstaging or
//! discarding one hunk. Reads run on a worker thread; the rows are laid out when they arrive.

use std::sync::Arc;

use lumen_core::jobs::{Job, JobPoll};
use lumen_input::KeyInput;

use crate::State;
use crate::git::scm::ops::{Effect, ScmOp, Step, StepKind};
use crate::git::scm::{ChangeScope, ScmBusy, ScmConfirm};
use crate::status::StatusMessage;
use crate::types::FocusArea;
use lumen_git::GitError;
use lumen_git::conflict::{ConflictChoice, ConflictError, ConflictLoad, ConflictView};
use lumen_git::diff::read::read_diff;
use lumen_git::diff::{
    CompareText, DiffJob, DiffLayout, DiffLoad, DiffSource, DiffView, LINE_H, ParsedDiff,
    TARGET_LINE_H, parse_diff,
};
use lumen_git::scm::{ScmArea, ScmEntry};

mod apply_hunk;
mod conflict;
mod read;
mod state;

impl State {
    // ---- hunk and file actions ---------------------------------------------------------------

    // ---- keys for the diff -----------------------------------------------------------------
}
