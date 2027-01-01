//! The unfinished merge, rebase, cherry-pick, revert or bisect of the repository: what the panel
//! shows of it and the steps that go on with it or end it.

use super::{Effect, Step, StepKind, git_step};
use crate::State;
use crate::git::scm::NoticeKind;
use lumen_git::scm::history::DepthConfirm;
use lumen_git::scm::{Operation, ScmArea};
use lumen_i18n::tr;

/// The unfinished operation of a repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationKind {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

impl OperationKind {
    pub(crate) fn from_label(label: &str) -> Option<Self> {
        match label {
            "Merge in progress" => Some(Self::Merge),
            "Rebase in progress" => Some(Self::Rebase),
            "Cherry-pick in progress" => Some(Self::CherryPick),
            "Revert in progress" => Some(Self::Revert),
            "Bisect in progress" => Some(Self::Bisect),
            _ => None,
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
            Self::Bisect => "bisect",
        }
    }
}

/// What the banner of an unfinished operation does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationStep {
    Continue,
    Skip,
    Abort,
}

impl State {
    /// The unfinished operation the repository records, if any.
    pub fn scm_operation(&self) -> Option<OperationKind> {
        self.scm
            .snapshot
            .as_ref()
            .and_then(|s| s.operation.as_ref())
            .and_then(|found| OperationKind::from_label(found.label))
    }

    /// The unfinished operation when nobody is known to have started it: Lumen does nothing with
    /// it until the person says that they did.
    pub fn scm_unknown_operation(&self) -> Option<&Operation> {
        let snapshot = self.scm.snapshot.as_ref()?;
        snapshot.operation.as_ref().filter(|found| found.unknown)
    }

    /// The person started the operation the banner shows.
    pub fn scm_operation_is_mine(&mut self) {
        let Some(shown) = self.scm_unknown_operation().cloned() else {
            return;
        };
        let steps = vec![Step {
            label: "Operation",
            kind: StepKind::OwnOperation(Box::new(shown)),
        }];
        self.depth_run("git operation", steps, tr("git.op.mine_done"), Effect::None);
    }

    /// Continue, skip or abort the unfinished operation.
    pub fn scm_operation_step(&mut self, step: OperationStep) {
        let Some(kind) = self.scm_operation() else {
            return;
        };
        if self.scm_unknown_operation().is_some() {
            self.depth_notice(NoticeKind::Error, tr("git.op.confirm_first"));
            return;
        }
        match step {
            OperationStep::Abort => {
                self.scm.depth.confirm = Some(DepthConfirm::AbortOperation);
            }
            OperationStep::Skip if kind != OperationKind::Merge => {
                self.scm.depth.confirm_id = self.scm_head_id();
                self.scm.depth.confirm = Some(DepthConfirm::SkipCommit);
            }
            _ => self.scm_operation_run(step),
        }
    }

    pub(super) fn scm_operation_run(&mut self, step: OperationStep) {
        self.scm_operation_run_after(step, Vec::new());
    }

    pub(super) fn scm_operation_run_after(&mut self, step: OperationStep, mut steps: Vec<Step>) {
        let Some(kind) = self.scm_operation() else {
            return;
        };
        if step == OperationStep::Continue
            && self
                .scm
                .snapshot
                .as_ref()
                .is_some_and(|s| s.count(ScmArea::Conflicts) > 0)
        {
            self.depth_notice(NoticeKind::Error, tr("git.depth.resolve_first"));
            return;
        }
        let verb = kind.verb();
        let args: Vec<&str> = match (kind, step) {
            (OperationKind::Merge, OperationStep::Continue) => {
                vec!["-c", "core.editor=true", "commit", "--no-edit"]
            }
            (OperationKind::Bisect, OperationStep::Abort) => vec!["bisect", "reset"],
            (OperationKind::Merge, OperationStep::Skip)
            | (OperationKind::Bisect, OperationStep::Continue | OperationStep::Skip) => {
                self.depth_notice(NoticeKind::Info, tr("git.depth.no_skip"));
                return;
            }
            (_, OperationStep::Continue) => vec!["-c", "core.editor=true", verb, "--continue"],
            (_, OperationStep::Skip) => vec![verb, "--skip"],
            (_, OperationStep::Abort) => vec![verb, "--abort"],
        };
        let done = match step {
            OperationStep::Abort => tr("git.depth.operation_aborted"),
            _ => tr("git.depth.operation_continued"),
        };
        steps.push(git_step("Operation", &args));
        self.depth_run("git operation", steps, done, Effect::None);
    }

    /// The note at the end of a changed file's row: what differs inside a submodule, or that its
    /// content is read without the filter the repository has for it. `None` for other files.
    #[must_use]
    pub fn scm_entry_note(&self, entry: &lumen_git::scm::ScmEntry) -> Option<String> {
        if let Some(label) = self.scm_submodule_label(&entry.path) {
            return Some(label);
        }
        let snapshot = self.scm.snapshot.as_ref()?;
        let on_disk = !matches!(entry.area, ScmArea::Staged | ScmArea::Branch);
        (on_disk && snapshot.unfiltered.contains(&entry.path)).then(|| tr("git.filter.row"))
    }
}
