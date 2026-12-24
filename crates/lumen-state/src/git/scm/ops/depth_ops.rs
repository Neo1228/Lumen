//! Commands of the depth views: stashes, branches, undoing the last commit, rebasing and
//! finishing or aborting an unfinished merge, rebase, cherry-pick or revert, and the bulk
//! actions on the selected files.

use super::{Effect, Step, StepKind, git_step, paths_step, strings};
use std::path::Path;
use std::time::Duration;

use crate::State;
use crate::git::GitError;
use crate::git::scm::depth::{BranchEdit, DepthConfirm, ScmView};
use crate::git::scm::read::git_text;
use crate::git::scm::{NoticeKind, ScmArea, ScmBusy, ScmNotice};
use crate::i18n::tr;
use crate::status::StatusMessage;

/// The unfinished operation of a repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationKind {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl OperationKind {
    pub(crate) fn from_label(label: &str) -> Option<Self> {
        match label {
            "Merge in progress" => Some(Self::Merge),
            "Rebase in progress" => Some(Self::Rebase),
            "Cherry-pick in progress" => Some(Self::CherryPick),
            "Revert in progress" => Some(Self::Revert),
            _ => None,
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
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

/// Fast-forward `origin`'s copy of `upstream`'s default branch without touching the
/// working tree. Refused when the fork has commits of its own on that branch.
pub(super) fn fork_sync(root: &Path, timeout: Duration) -> Result<String, GitError> {
    let remotes = git_text(root, &["remote"], timeout)?;
    let has = |name: &str| remotes.lines().any(|line| line.trim() == name);
    if !has("origin") || !has("upstream") {
        return Err(GitError::Local(tr("git.depth.fork_remotes_missing")));
    }
    let head = git_text(
        root,
        &["ls-remote", "--symref", "upstream", "HEAD"],
        timeout,
    )?;
    let Some(branch) = head.lines().find_map(|line| {
        line.strip_prefix("ref: refs/heads/")?
            .split_whitespace()
            .next()
    }) else {
        return Err(GitError::Local(tr("git.depth.fork_no_default")));
    };
    let fetch = |remote: &str| {
        let spec = format!("+refs/heads/{branch}:refs/remotes/{remote}/{branch}");
        git_text(root, &["fetch", "--no-tags", remote, &spec], timeout)
    };
    fetch("upstream")?;
    fetch("origin")?;
    let range = format!("refs/remotes/origin/{branch}...refs/remotes/upstream/{branch}");
    let counts = git_text(
        root,
        &["rev-list", "--left-right", "--count", &range],
        timeout,
    )?;
    let mut counts = counts.split_whitespace();
    if counts.next() != Some("0") {
        return Err(GitError::Local(tr("git.depth.fork_diverged")));
    }
    if counts.next() == Some("0") {
        return Ok(String::new());
    }
    let spec = format!("refs/remotes/upstream/{branch}:refs/heads/{branch}");
    git_text(root, &["push", "origin", &spec], timeout)
}

/// A branch name git accepts, or why not.
pub(crate) fn check_branch_name(name: &str) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("git.depth.name_empty");
    }
    let bad = name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
        || name.ends_with('.')
        || name.ends_with(".lock")
        || name.contains("..")
        || name.contains("//")
        || name.contains("@{")
        || name == "@"
        || name
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c));
    if bad {
        Err("git.depth.name_invalid")
    } else {
        Ok(())
    }
}

impl State {
    pub(crate) fn depth_notice(&mut self, kind: NoticeKind, text: String) {
        self.status = match kind {
            NoticeKind::Error => StatusMessage::error(text.clone()),
            NoticeKind::Info => StatusMessage::info(text.clone()),
        };
        self.scm.notice = Some(ScmNotice { kind, text });
    }

    fn depth_run(&mut self, label: &str, steps: Vec<Step>, done: String, effect: Effect) {
        let op = self.scm_op(ScmBusy::Stage, label, steps, &done, effect);
        self.scm_queue(op);
    }

    // ---- stashes ---------------------------------------------------------------------------

    /// Stash the working changes (untracked files included) with the text of the field as name.
    pub fn scm_stash_push(&mut self) {
        let changes = self.scm.snapshot.as_ref().map_or(0, |s| {
            s.count(ScmArea::Changes) + s.count(ScmArea::Staged) + s.count(ScmArea::Untracked)
        });
        if changes == 0 {
            self.depth_notice(NoticeKind::Info, tr("git.depth.nothing_to_stash"));
            return;
        }
        let message = self.scm.filter.text().trim().to_owned();
        // `--literal-pathspecs` (set for every panel command) makes stash leave untracked files behind.
        let mut args = vec![
            "--no-literal-pathspecs",
            "stash",
            "push",
            "--include-untracked",
        ];
        if !message.is_empty() {
            args.extend(["-m", &message]);
        }
        let steps = vec![git_step("Stash", &args)];
        self.scm.filter.set_text("");
        self.depth_run(
            "git stash push",
            steps,
            tr("git.depth.stashed"),
            Effect::None,
        );
    }

    fn stash_id(&self, index: usize) -> Option<String> {
        self.scm
            .depth
            .stashes
            .iter()
            .find(|s| s.index == index)
            .map(|s| s.id.clone())
    }

    /// Apply a stash and keep it.
    pub fn scm_stash_apply(&mut self, index: usize) {
        let Some(id) = self.stash_id(index) else {
            return;
        };
        let steps = vec![git_step(
            "Apply stash",
            &["--no-literal-pathspecs", "stash", "apply", &id],
        )];
        self.depth_run(
            "git stash apply",
            steps,
            tr("git.depth.stash_applied"),
            Effect::None,
        );
    }

    /// Apply a stash and drop it.
    pub fn scm_stash_pop(&mut self, index: usize) {
        let Some(id) = self.stash_id(index) else {
            return;
        };
        let steps = vec![
            git_step(
                "Pop stash",
                &["--no-literal-pathspecs", "stash", "apply", &id],
            ),
            Step {
                label: "Drop stash",
                kind: StepKind::DropStash { id },
            },
        ];
        self.depth_run(
            "git stash pop",
            steps,
            tr("git.depth.stash_popped"),
            Effect::None,
        );
    }

    /// Ask before dropping a stash.
    pub fn scm_stash_request_drop(&mut self, index: usize) {
        self.scm.depth.confirm_id = self.stash_id(index);
        self.scm.depth.confirm = Some(DepthConfirm::DropStash(index));
    }

    // ---- branches --------------------------------------------------------------------------

    /// Copy a branch name to the clipboard.
    pub fn scm_branch_copy(&mut self, name: &str) {
        if !name.trim().is_empty() {
            self.copy_text(name, "branch");
        }
    }

    /// Switch to a branch (a remote branch gets a tracking local branch). A dirty worktree is
    /// refused with an explanation before git runs.
    pub fn scm_branch_checkout(&mut self, name: &str) {
        if self.scm_branch_dirty() {
            self.depth_notice(NoticeKind::Error, tr("git.depth.dirty_blocker"));
            return;
        }
        let remote = self
            .scm
            .depth
            .branches
            .iter()
            .any(|b| b.remote && b.name == name);
        let args: Vec<&str> = if remote {
            vec!["switch", "--track", name]
        } else {
            vec!["switch", name]
        };
        let steps = vec![git_step("Switch", &args)];
        let done = crate::i18n::tr_args(
            "git.depth.switched",
            &[(
                "name",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
            )],
        );
        self.depth_run("git switch", steps, done, Effect::None);
    }

    fn scm_branch_dirty(&self) -> bool {
        self.scm.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot.count(ScmArea::Changes)
                + snapshot.count(ScmArea::Staged)
                + snapshot.count(ScmArea::Untracked)
                + snapshot.count(ScmArea::Conflicts)
                > 0
        })
    }

    /// Check out a commit (detached HEAD). Refused on a dirty worktree.
    pub fn scm_commit_checkout(&mut self, id: &str) {
        if self.scm_branch_dirty() {
            self.depth_notice(NoticeKind::Error, tr("git.depth.dirty_blocker"));
            return;
        }
        let steps = vec![git_step("Check out commit", &["switch", "--detach", id])];
        self.depth_run(
            "git switch --detach",
            steps,
            tr("git.depth.commit_checked_out"),
            Effect::None,
        );
    }

    /// Apply a commit onto the current branch. Refused on a dirty worktree.
    pub fn scm_commit_cherry_pick(&mut self, id: &str) {
        if self.scm_branch_dirty() {
            self.depth_notice(NoticeKind::Error, tr("git.depth.dirty_blocker"));
            return;
        }
        let steps = vec![git_step("Cherry-pick commit", &["cherry-pick", id])];
        self.depth_run(
            "git cherry-pick",
            steps,
            tr("git.depth.cherry_picked"),
            Effect::None,
        );
    }

    /// Revert a commit with a new commit. Refused on a dirty worktree.
    pub fn scm_commit_revert(&mut self, id: &str) {
        if self.scm_branch_dirty() {
            self.depth_notice(NoticeKind::Error, tr("git.depth.dirty_blocker"));
            return;
        }
        let steps = vec![git_step("Revert commit", &["revert", "--no-edit", id])];
        self.depth_run("git revert", steps, tr("git.depth.reverted"), Effect::None);
    }

    /// Open the name field to create a branch from `HEAD`.
    pub fn scm_branch_begin_create(&mut self) {
        self.scm.depth.branch_start = None;
        self.scm.depth.view = ScmView::Branches;
        self.scm.depth.branch_edit = Some(BranchEdit::Create);
        self.scm.filter.set_text("");
        self.scm_focus_field(crate::git::scm::ScmField::Filter);
    }

    /// Open the name field to create a branch that starts at commit `id`.
    pub(crate) fn scm_branch_begin_create_at(&mut self, id: &str) {
        self.scm_branch_begin_create();
        self.scm.depth.branch_start = Some(id.to_owned());
    }

    /// Merge commit `id` into the current branch. Refused on a dirty worktree.
    pub(crate) fn scm_commit_merge(&mut self, id: &str) {
        if self.scm_branch_dirty() {
            self.depth_notice(NoticeKind::Error, tr("git.depth.dirty_blocker"));
            return;
        }
        let steps = vec![git_step("Merge commit", &["merge", "--no-edit", id])];
        self.depth_run(
            "git merge",
            steps,
            tr("git.depth.commit_merged"),
            Effect::None,
        );
    }

    /// Rebase the current branch onto commit `id`, stashing tracked changes around it.
    pub(crate) fn scm_commit_rebase(&mut self, id: &str) {
        let steps = vec![git_step("Rebase", &["rebase", "--autostash", id])];
        self.depth_run(
            "git rebase",
            steps,
            tr("git.depth.commit_rebased"),
            Effect::None,
        );
    }

    /// What differs inside the changed submodule at `path`; `None` for ordinary files.
    #[must_use]
    pub fn scm_submodule_label(&self, path: &str) -> Option<String> {
        let state = self.scm.snapshot.as_ref()?.submodules.get(path)?;
        let parts: Vec<String> = [
            (state.commit_changed, "git.submodule.commits"),
            (state.modified, "git.submodule.modified"),
            (state.untracked, "git.submodule.untracked"),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, id)| tr(id))
        .collect();
        let mut label = tr("git.submodule.name");
        if !parts.is_empty() {
            label = format!("{label} · {}", parts.join(", "));
        }
        Some(label)
    }

    /// Check out the recorded commit of one submodule, or of all of them.
    pub fn scm_submodule_update(&mut self, path: Option<&str>) {
        self.scm.menu = None;
        let mut args = vec!["submodule", "update", "--init", "--recursive"];
        if let Some(path) = path {
            args.extend(["--", path]);
        }
        let steps = vec![git_step("Update submodules", &args)];
        self.depth_run(
            "git submodule update",
            steps,
            tr("git.depth.submodules_updated"),
            Effect::ReloadDiff,
        );
    }

    /// Fast-forward the fork's default branch on `origin` to `upstream`'s.
    pub fn scm_fork_sync(&mut self) {
        self.scm.menu = None;
        let steps = vec![Step {
            label: "Sync fork",
            kind: StepKind::ForkSync,
        }];
        let mut op = self.scm_op(
            ScmBusy::Stage,
            "git fork sync",
            steps,
            &tr("git.depth.fork_synced"),
            Effect::None,
        );
        op.timeout = Duration::from_secs(300);
        self.scm_queue(op);
    }

    /// Open the name field to rename `name`.
    pub fn scm_branch_begin_rename(&mut self, name: &str) {
        self.scm.depth.view = ScmView::Branches;
        self.scm.depth.branch_edit = Some(BranchEdit::Rename(name.to_owned()));
        self.scm.filter.set_text(name);
        self.scm_focus_field(crate::git::scm::ScmField::Filter);
    }

    pub fn scm_branch_cancel_edit(&mut self) {
        self.scm.depth.branch_edit = None;
        self.scm.filter.set_text("");
    }

    /// Create or rename with the name in the field.
    pub fn scm_branch_commit_edit(&mut self) {
        let Some(edit) = self.scm.depth.branch_edit.clone() else {
            return;
        };
        let name = self.scm.filter.text().trim().to_owned();
        if let Err(id) = check_branch_name(&name) {
            self.depth_notice(NoticeKind::Error, tr(id));
            return;
        }
        if self
            .scm
            .depth
            .branches
            .iter()
            .any(|b| !b.remote && b.name == name)
            && edit != BranchEdit::Rename(name.clone())
        {
            self.depth_notice(NoticeKind::Error, tr("git.depth.name_taken"));
            return;
        }
        let start = self.scm.depth.branch_start.take();
        let (steps, done, label) = match &edit {
            BranchEdit::Create => (
                vec![git_step(
                    "Create branch",
                    &["switch", "-c", &name]
                        .into_iter()
                        .chain(start.as_deref())
                        .collect::<Vec<_>>(),
                )],
                tr("git.depth.branch_created"),
                "git switch -c",
            ),
            BranchEdit::Rename(old) => (
                vec![git_step("Rename branch", &["branch", "-m", old, &name])],
                tr("git.depth.branch_renamed"),
                "git branch -m",
            ),
        };
        self.scm.depth.branch_edit = None;
        self.scm.filter.set_text("");
        self.depth_run(label, steps, done, Effect::None);
    }

    /// Ask before deleting a local branch.
    pub fn scm_branch_request_delete(&mut self, name: &str) {
        let is_current = self
            .scm
            .depth
            .branches
            .iter()
            .any(|b| b.name == name && b.current);
        if is_current {
            self.depth_notice(NoticeKind::Error, tr("git.depth.cannot_delete_current"));
            return;
        }
        self.scm.depth.confirm_id = self
            .scm
            .depth
            .branches
            .iter()
            .find(|b| !b.remote && b.name == name)
            .map(|b| b.id.clone())
            .filter(|id| !id.is_empty());
        self.scm.depth.confirm = Some(DepthConfirm::DeleteBranch {
            name: name.to_owned(),
            force: false,
        });
    }

    // ---- confirmation ----------------------------------------------------------------------

    pub fn scm_depth_cancel_confirm(&mut self) {
        self.scm.depth.confirm = None;
    }

    /// The user confirmed the depth action that waits.
    pub fn scm_depth_confirm(&mut self) {
        let Some(confirm) = self.scm.depth.confirm.take() else {
            return;
        };
        match confirm {
            DepthConfirm::DropStash(_) => {
                let Some(id) = self.scm.depth.confirm_id.clone() else {
                    return;
                };
                let steps = vec![Step {
                    label: "Drop stash",
                    kind: StepKind::DropStash { id },
                }];
                self.depth_run(
                    "git stash drop",
                    steps,
                    tr("git.depth.stash_dropped"),
                    Effect::None,
                );
            }
            DepthConfirm::DeleteBranch { name, force } => {
                let flag = if force { "-D" } else { "-d" };
                self.scm.ops.last_delete = (!force).then(|| name.clone());
                let mut steps = self.expect_step(&format!("refs/heads/{name}"));
                steps.push(git_step("Delete branch", &["branch", flag, &name]));
                self.depth_run(
                    "git branch -d",
                    steps,
                    tr("git.depth.branch_deleted"),
                    Effect::None,
                );
            }
            DepthConfirm::UndoCommit => self.scm_undo_last_commit_now(),
            DepthConfirm::DiscardSelection => self.scm_bulk_discard_now(),
            DepthConfirm::AbortOperation => self.scm_operation_run(OperationStep::Abort),
            DepthConfirm::SkipCommit => {
                // Skipping drops the commit being applied: the one the question was about.
                let expect = self.expect_step("HEAD");
                self.scm_operation_run_after(OperationStep::Skip, expect);
            }
        }
    }

    /// The check that `rev` has not moved since the confirmation was asked, when it was known.
    fn expect_step(&self, rev: &str) -> Vec<Step> {
        self.scm
            .depth
            .confirm_id
            .iter()
            .map(|id| Step {
                label: "Check",
                kind: StepKind::Expect {
                    rev: rev.to_owned(),
                    id: id.clone(),
                },
            })
            .collect()
    }

    fn scm_head_id(&self) -> Option<String> {
        self.scm
            .snapshot
            .as_ref()
            .map(|s| s.head.clone())
            .filter(|head| !head.is_empty())
    }

    /// After a failed delete: a branch with unmerged commits asks for a second, forced try.
    pub(crate) fn scm_depth_after_failure(&mut self, said: &str) {
        let Some(name) = self.scm.ops.last_delete.take() else {
            return;
        };
        if said.contains("not fully merged") {
            self.scm.depth.confirm = Some(DepthConfirm::DeleteBranch { name, force: true });
        }
    }

    // ---- undo, rebase, unfinished operations -----------------------------------------------

    /// Ask before moving the last commit back into the index.
    pub fn scm_request_undo_commit(&mut self) {
        self.scm.menu = None;
        if !self.scm.snapshot.as_ref().is_some_and(|s| s.has_commits) {
            self.depth_notice(NoticeKind::Error, tr("git.depth.nothing_to_undo"));
            return;
        }
        self.scm.depth.confirm_id = self.scm_head_id();
        self.scm.depth.confirm = Some(DepthConfirm::UndoCommit);
    }

    /// Soft-reset to the parent: the commit's changes stay staged and its message returns to
    /// the commit box.
    fn scm_undo_last_commit_now(&mut self) {
        let reset = Step {
            label: "Undo commit",
            kind: StepKind::GitOrElse {
                args: strings(&["reset", "--soft", "HEAD~1"]),
                fallback: strings(&["update-ref", "-d", "HEAD"]),
            },
        };
        // The message is read back from `ORIG_HEAD`, which a root commit's removal never sets.
        let remember = git_step("Remember commit", &["update-ref", "ORIG_HEAD", "HEAD"]);
        let mut steps = self.expect_step("HEAD");
        steps.extend([
            remember,
            reset,
            Step {
                label: "Read message",
                kind: StepKind::Read(strings(&["log", "-1", "--format=%B", "ORIG_HEAD"])),
            },
        ]);
        self.depth_run(
            "git reset --soft",
            steps,
            tr("git.depth.commit_undone"),
            Effect::RestoreMessage,
        );
    }

    /// Rebase the current branch onto the comparison base.
    pub fn scm_rebase_onto_base(&mut self) {
        self.scm.menu = None;
        let Some(base) = self.scm_base().map(str::to_owned) else {
            self.depth_notice(NoticeKind::Error, tr("git.depth.no_base"));
            return;
        };
        // A rebase refuses a dirty tree; stash tracked changes around it and put them back after.
        let dirty = self
            .scm
            .snapshot
            .as_ref()
            .is_some_and(|s| s.count(ScmArea::Staged) + s.count(ScmArea::Changes) > 0);
        let steps = if dirty {
            vec![git_step("Rebase", &["rebase", "--autostash", &base])]
        } else {
            vec![git_step("Rebase", &["rebase", &base])]
        };
        let done = crate::i18n::tr_args(
            "git.depth.rebased",
            &[(
                "base",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&base)),
            )],
        );
        self.depth_run("git rebase", steps, done, Effect::None);
    }

    /// The unfinished operation the repository records, if any.
    pub fn scm_operation(&self) -> Option<OperationKind> {
        self.scm
            .snapshot
            .as_ref()
            .and_then(|s| s.operation)
            .and_then(OperationKind::from_label)
    }

    /// Continue, skip or abort the unfinished operation.
    pub fn scm_operation_step(&mut self, step: OperationStep) {
        let Some(kind) = self.scm_operation() else {
            return;
        };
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

    fn scm_operation_run(&mut self, step: OperationStep) {
        self.scm_operation_run_after(step, Vec::new());
    }

    fn scm_operation_run_after(&mut self, step: OperationStep, mut steps: Vec<Step>) {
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
            (OperationKind::Merge, OperationStep::Skip) => {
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

    // ---- bulk selection --------------------------------------------------------------------

    /// The pointer went down with these modifiers (the next row press reads them).
    pub(crate) fn scm_note_modifiers(&mut self, shift: bool, cmd: bool) {
        self.scm.depth.press_mods = Some((shift, cmd, std::time::Instant::now()));
    }

    /// A press on a file row: Cmd/Ctrl toggles it in the selection, Shift selects the range from
    /// the last one, a plain press opens its diff.
    pub fn scm_entry_press(&mut self, entry: &crate::git::scm::ScmEntry) {
        let (shift, cmd) = self
            .scm
            .depth
            .press_mods
            .take()
            .filter(|(_, _, at)| at.elapsed() < Duration::from_secs(3))
            .map_or((false, false), |(s, c, _)| (s, c));
        if cmd {
            self.scm_select_toggle(entry.area, &entry.path);
        } else if shift {
            self.scm_select_range(entry.area, &entry.path);
        } else {
            self.scm_open_entry(entry);
        }
    }

    pub(crate) fn selection_key(area: ScmArea, path: &str) -> String {
        format!("{area:?}\t{path}")
    }

    pub fn scm_is_selected(&self, area: ScmArea, path: &str) -> bool {
        self.scm
            .depth
            .selection
            .contains(&Self::selection_key(area, path))
    }

    /// Selected files, as `(area, path)` in list order.
    pub fn scm_selected(&self) -> Vec<(ScmArea, String)> {
        let Some(snapshot) = self.scm.snapshot.as_ref() else {
            return Vec::new();
        };
        snapshot
            .entries
            .iter()
            .filter(|e| self.scm_is_selected(e.area, &e.path))
            .map(|e| (e.area, e.path.clone()))
            .collect()
    }

    /// Cmd/Ctrl-click: add or remove one file.
    pub fn scm_select_toggle(&mut self, area: ScmArea, path: &str) {
        let key = Self::selection_key(area, path);
        if !self.scm.depth.selection.remove(&key) {
            self.scm.depth.selection.insert(key.clone());
        }
        self.scm.depth.anchor = Some(key);
    }

    /// Shift-click: select every row between the anchor and this one.
    pub fn scm_select_range(&mut self, area: ScmArea, path: &str) {
        let key = Self::selection_key(area, path);
        let rows: Vec<String> = self
            .scm_rows()
            .iter()
            .filter_map(|row| match row {
                crate::git::scm::ScmRow::Entry { entry, .. } => {
                    Some(Self::selection_key(entry.area, &entry.path))
                }
                _ => None,
            })
            .collect();
        let anchor = self.scm.depth.anchor.clone().unwrap_or_else(|| key.clone());
        let (a, b) = (
            rows.iter().position(|k| *k == anchor),
            rows.iter().position(|k| *k == key),
        );
        match (a, b) {
            (Some(a), Some(b)) => {
                let (lo, hi) = (a.min(b), a.max(b));
                self.scm
                    .depth
                    .selection
                    .extend(rows[lo..=hi].iter().cloned());
            }
            _ => {
                self.scm.depth.selection.insert(key.clone());
                self.scm.depth.anchor = Some(key);
            }
        }
    }

    pub fn scm_select_clear(&mut self) {
        self.scm.depth.selection.clear();
        self.scm.depth.anchor = None;
        if matches!(self.scm.depth.confirm, Some(DepthConfirm::DiscardSelection)) {
            self.scm.depth.confirm = None;
        }
    }

    /// Drop selected rows that are not in the repository any more.
    pub(crate) fn scm_select_prune(&mut self) {
        if self.scm.depth.selection.is_empty() {
            return;
        }
        let live: std::collections::HashSet<String> = self
            .scm
            .snapshot
            .iter()
            .flat_map(|s| s.entries.iter())
            .map(|e| Self::selection_key(e.area, &e.path))
            .collect();
        self.scm.depth.selection.retain(|k| live.contains(k));
        if self.scm.depth.selection.is_empty() {
            self.scm.depth.anchor = None;
        }
    }

    fn selected_in(&self, areas: &[ScmArea]) -> Vec<String> {
        self.scm_selected()
            .into_iter()
            .filter(|(a, _)| areas.contains(a))
            .map(|(_, p)| p)
            .collect()
    }

    /// Stage every selected file that is not staged.
    pub fn scm_bulk_stage(&mut self) {
        let paths = self.selected_in(&[ScmArea::Changes, ScmArea::Untracked, ScmArea::Conflicts]);
        if paths.is_empty() {
            return;
        }
        let steps = vec![paths_step("Stage", &["add", "-A"], paths)];
        self.depth_run("git add", steps, String::new(), Effect::None);
        self.scm_select_clear();
    }

    /// Unstage every selected staged file.
    pub fn scm_bulk_unstage(&mut self) {
        let mut paths = Vec::new();
        for entry in self
            .scm
            .snapshot
            .iter()
            .flat_map(|s| s.entries.iter())
            .filter(|e| e.area == ScmArea::Staged && self.scm_is_selected(e.area, &e.path))
        {
            paths.push(entry.path.clone());
            paths.extend(entry.old_path.clone());
        }
        if paths.is_empty() {
            return;
        }
        let op = self.scm_unstage_op(paths);
        self.scm_queue(op);
        self.scm_select_clear();
    }

    /// Ask before discarding every selected unstaged file.
    pub fn scm_bulk_request_discard(&mut self) {
        if self
            .selected_in(&[ScmArea::Changes, ScmArea::Untracked])
            .is_empty()
        {
            return;
        }
        let paths = self.selected_in(&[ScmArea::Changes, ScmArea::Untracked]);
        self.scm.depth.confirm_files = self.scm_file_marks(&paths);
        self.scm.confirm = None;
        self.scm.depth.confirm = Some(DepthConfirm::DiscardSelection);
    }

    fn scm_bulk_discard_now(&mut self) {
        let paths = self.selected_in(&[ScmArea::Changes, ScmArea::Untracked]);
        let marks = self.scm_file_marks(&paths);
        if marks != self.scm.depth.confirm_files {
            // Written while the question was up: ask again about what is there now.
            self.scm.depth.confirm_files = marks;
            self.scm.depth.confirm = Some(DepthConfirm::DiscardSelection);
            self.depth_notice(NoticeKind::Error, tr("git.depth.changed_since_confirm"));
            return;
        }
        let tracked = self.selected_in(&[ScmArea::Changes]);
        let untracked = self.selected_in(&[ScmArea::Untracked]);
        let total = tracked.len() + untracked.len();
        let mut steps = Vec::new();
        if !tracked.is_empty() {
            steps.push(paths_step("Discard", &["restore"], tracked));
        }
        if !untracked.is_empty() {
            steps.push(paths_step("Delete", &["clean", "-f", "-q"], untracked));
        }
        if steps.is_empty() {
            return;
        }
        let done = crate::i18n::tr_args(
            "a11y_i18n.plural.git.depth.discarded_n",
            &[(
                "n",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&total)),
            )],
        );
        self.depth_run("git discard", steps, done, Effect::ReloadDiff);
        self.scm_select_clear();
    }
}
