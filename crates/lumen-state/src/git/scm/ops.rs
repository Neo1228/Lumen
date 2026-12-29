//! Commands that change the repository for the panel: stage, unstage, discard, commit, amend,
//! push, pull, fetch and sync. Each is a list of steps run in order on a worker thread at the top
//! of the working tree; a failed step stops the list and its text is shown as it came from git.

mod conflict_ops;
mod depth_ops;
mod dir_ops;
mod pr_dialog;
pub(crate) use pr_dialog::create_request;
mod recovery;

pub use depth_ops::{OperationKind, OperationStep};

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::read::git_text;
use super::{
    NoticeKind, ScmArea, ScmBusy, ScmConfirm, ScmEntry, ScmNotice, ScmState, remote_timeout,
};
use crate::State;
use crate::git::GitError;
use crate::status::StatusMessage;

/// Paths a step passes on the command line before it switches to a pathspec file.
const INLINE_PATHS: usize = 30;

fn primary(kind: PrimaryKind, label: &str, disabled: bool, title: &str) -> ScmPrimary {
    ScmPrimary {
        kind,
        label: crate::i18n::tr_source(label),
        disabled,
        title: crate::i18n::tr_source(title),
        spinning: false,
    }
}

/// Commit button for a branch that tracks an upstream: sync, pull, push or up to date.
fn upstream_primary(snapshot: &super::ScmSnapshot) -> ScmPrimary {
    match (snapshot.ahead, snapshot.behind) {
        (a, b) if a > 0 && b > 0 => primary(
            PrimaryKind::Sync,
            "Sync",
            false,
            &crate::i18n::tr_args(
                "korean.git.pull_and_push_commits",
                &[
                    ("b", crate::i18n::Arg::Usize(b as usize)),
                    ("a", crate::i18n::Arg::Usize(a as usize)),
                ],
            ),
        ),
        (0, b) if b > 0 => primary(
            PrimaryKind::Pull,
            "Pull",
            false,
            &crate::i18n::tr_args(
                "korean.git.pull_commits",
                &[("b", crate::i18n::Arg::Usize(b as usize))],
            ),
        ),
        (a, 0) if a > 0 => primary(
            PrimaryKind::Push,
            "Push",
            false,
            &crate::i18n::tr_args(
                "korean.git.push_commits",
                &[("a", crate::i18n::Arg::Usize(a as usize))],
            ),
        ),
        _ => primary(
            PrimaryKind::Commit,
            "Commit",
            true,
            "Nothing to commit · up to date",
        ),
    }
}

/// One command of an operation.
#[derive(Clone, Debug)]
pub(crate) struct Step {
    pub(crate) label: &'static str,
    pub(crate) kind: StepKind,
}

#[derive(Clone, Debug)]
pub(crate) enum StepKind {
    /// `git <args>`.
    Git(Vec<String>),
    /// Fast-forward `origin`'s default branch to `upstream`'s.
    ForkSync,
    /// `git <args> -- <paths>`; many paths go through a pathspec file.
    Paths {
        args: Vec<String>,
        paths: Vec<String>,
    },
    /// `git apply <args> <patch file>` with the patch written for it.
    Apply { args: Vec<String>, patch: String },
    /// Fail unless `rev` still names the commit `id` that a confirmation was asked about.
    Expect { rev: String, id: String },
    /// Drop the stash whose commit is `id`, wherever it sits in the list now.
    DropStash { id: String },
    /// `git <args>` whose success output is the result of the operation.
    Read(Vec<String>),
    /// `git <args>`; when git says the first revision does not exist, `git <fallback>` instead.
    GitOrElse {
        args: Vec<String>,
        fallback: Vec<String>,
    },
}

/// What an operation changes in the panel once it ends well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// The commit went in: the message box empties.
    Committed,
    /// The open diff changed under the hunk action: read it again.
    ReloadDiff,
    /// The last commit's message comes back into the box.
    LoadMessage,
    /// An undone commit's message returns to the box (not in amend mode).
    RestoreMessage,
}

/// An operation waiting for its turn (git takes the index lock, so changes run one at a time).
#[derive(Clone, Debug)]
pub(crate) struct ScmOp {
    pub(crate) busy: ScmBusy,
    pub(crate) label: String,
    pub(crate) steps: Vec<Step>,
    pub(crate) timeout: Duration,
    pub(crate) done: String,
    pub(crate) effect: Effect,
}

/// The panel's queue of operations; the head one is running.
#[derive(Debug, Default)]
pub(crate) struct OpQueue {
    pub(crate) waiting: VecDeque<ScmOp>,
    pub(crate) running: bool,
    /// Branch a plain delete is running for (a forced delete may follow).
    pub(crate) last_delete: Option<String>,
}

/// What the commit button does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryKind {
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

fn git_step(label: &'static str, args: &[&str]) -> Step {
    Step {
        label,
        kind: StepKind::Git(strings(args)),
    }
}

fn paths_step(label: &'static str, args: &[&str], paths: Vec<String>) -> Step {
    Step {
        label,
        kind: StepKind::Paths {
            args: strings(args),
            paths,
        },
    }
}

fn scratch_path(ext: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "lumen-scm-{}-{}.{ext}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Run `steps` in `root`; the output of the last one, or the first failure.
pub(crate) fn run_steps(
    root: &Path,
    steps: &[Step],
    timeout: Duration,
) -> Result<String, GitError> {
    let mut last = String::new();
    for step in steps {
        last = run_step(root, step, timeout).map_err(|err| {
            if steps.len() > 1 {
                GitError::Step(step.label, Box::new(err))
            } else {
                err
            }
        })?;
    }
    Ok(last)
}

fn run_step(root: &Path, step: &Step, timeout: Duration) -> Result<String, GitError> {
    match &step.kind {
        StepKind::Git(args) | StepKind::Read(args) => {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            git_text(root, &args, timeout)
        }
        StepKind::GitOrElse { args, fallback } => {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            match git_text(root, &refs, timeout) {
                Err(GitError::Command(said))
                    if said.contains("unknown revision")
                        || said.contains("ambiguous argument")
                        || said.contains("bad revision") =>
                {
                    let refs: Vec<&str> = fallback.iter().map(String::as_str).collect();
                    git_text(root, &refs, timeout)
                }
                other => other,
            }
        }
        StepKind::Expect { rev, id } => {
            let now = git_text(root, &["rev-parse", "--verify", "--quiet", rev], timeout)
                .unwrap_or_default();
            if now.trim().starts_with(id.as_str()) {
                Ok(String::new())
            } else {
                Err(GitError::Local(crate::i18n::tr(
                    "git.depth.changed_since_confirm",
                )))
            }
        }
        StepKind::DropStash { id } => {
            let list = git_text(root, &["stash", "list", "--format=%gd %H"], timeout)?;
            let name = list
                .lines()
                .filter_map(|line| line.split_once(' '))
                .find(|(_, commit)| commit.trim() == id)
                .map(|(name, _)| name.to_owned());
            match name {
                Some(name) => git_text(root, &["stash", "drop", &name], timeout),
                None => Err(GitError::Local(crate::i18n::tr(
                    "git.depth.changed_since_confirm",
                ))),
            }
        }
        StepKind::ForkSync => depth_ops::fork_sync(root, timeout),
        StepKind::Paths { args, paths } => run_with_paths(root, args, paths, timeout),
        StepKind::Apply { args, patch } => {
            let file = scratch_path("patch");
            std::fs::write(&file, patch).map_err(|e| {
                GitError::Local(crate::i18n::tr_with(
                    "korean.msg.cannot_write_the_patch",
                    &[("e", &e)],
                ))
            })?;
            let file_arg = file.to_string_lossy().into_owned();
            let mut full = vec!["apply".to_owned()];
            full.extend(args.iter().cloned());
            full.push(file_arg);
            let refs: Vec<&str> = full.iter().map(String::as_str).collect();
            let out = git_text(root, &refs, timeout);
            let _ = std::fs::remove_file(&file);
            out
        }
    }
}

fn run_with_paths(
    root: &Path,
    args: &[String],
    paths: &[String],
    timeout: Duration,
) -> Result<String, GitError> {
    let mut full: Vec<String> = args.to_vec();
    let mut file = None;
    if paths.len() <= INLINE_PATHS {
        full.push("--".to_owned());
        full.extend(paths.iter().cloned());
    } else {
        let list = scratch_path("paths");
        let mut bytes = Vec::new();
        for path in paths {
            bytes.extend_from_slice(path.as_bytes());
            bytes.push(0);
        }
        std::fs::write(&list, bytes).map_err(|e| {
            GitError::Local(crate::i18n::tr_with(
                "korean.msg.cannot_write_the_path_list",
                &[("e", &e)],
            ))
        })?;
        full.push(format!("--pathspec-from-file={}", list.display()));
        full.push("--pathspec-file-nul".to_owned());
        file = Some(list);
    }
    let refs: Vec<&str> = full.iter().map(String::as_str).collect();
    let out = git_text(root, &refs, timeout);
    if let Some(file) = file {
        let _ = std::fs::remove_file(file);
    }
    out
}

/// First line of what git said, for the status line.
fn headline(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or(text);
    lumen_core::textutil::head(line.trim(), 160).to_owned()
}

impl ScmState {
    fn staged_count(&self) -> usize {
        self.snapshot
            .as_ref()
            .map_or(0, |s| s.count(ScmArea::Staged))
    }

    fn stageable(&self) -> usize {
        self.snapshot.as_ref().map_or(0, |s| {
            s.count(ScmArea::Changes) + s.count(ScmArea::Untracked)
        })
    }

    fn conflicts(&self) -> usize {
        self.snapshot
            .as_ref()
            .map_or(0, |s| s.count(ScmArea::Conflicts))
    }

    fn message_text(&self) -> String {
        self.message.text().trim().to_owned()
    }
}

impl State {
    /// Queue `op` and start it when nothing else runs.
    pub(crate) fn scm_queue(&mut self, op: ScmOp) {
        self.scm.notice = None;
        self.scm.ops.waiting.push_back(op);
        self.scm_start_next();
    }

    fn scm_start_next(&mut self) {
        if self.scm.ops.running {
            return;
        }
        let Some(op) = self.scm.ops.waiting.pop_front() else {
            return;
        };
        self.scm.ops.running = true;
        self.scm.busy = Some(op.busy);
        let root = self.scm_root();
        let steps = op.steps.clone();
        let timeout = op.timeout;
        let effect = op.effect;
        let done_text = op.done.clone();
        let busy = op.busy;
        self.spawn_task(
            op.label,
            move || run_steps(&root, &steps, timeout),
            move |s, result| s.scm_op_finished(busy, effect, &done_text, result),
        );
    }

    fn scm_op_finished(
        &mut self,
        busy: ScmBusy,
        effect: Effect,
        done: &str,
        result: Result<String, GitError>,
    ) {
        self.scm.ops.running = false;
        self.scm.busy = None;
        let current = self.task_workspace_is_current();
        match result {
            Ok(text) => {
                if current {
                    self.scm.depth.recovery = None;
                    self.scm_apply_effect(effect, &text);
                    let shown = if done.is_empty() {
                        headline(&text)
                    } else {
                        done.to_owned()
                    };
                    self.scm.notice = (!shown.is_empty()).then(|| ScmNotice {
                        kind: NoticeKind::Info,
                        text: shown.clone(),
                    });
                    self.status = StatusMessage::success(shown);
                }
            }
            Err(err) => {
                if current {
                    let said = err.to_string();
                    let what = match busy {
                        ScmBusy::Commit => crate::i18n::tr("state.msg.commit"),
                        ScmBusy::Push => crate::i18n::tr("state.msg.push"),
                        ScmBusy::Pull => crate::i18n::tr("state.msg.pull"),
                        ScmBusy::Sync => crate::i18n::tr("inspector.tabs.sync"),
                        ScmBusy::Fetch => crate::i18n::tr("newws.fetch"),
                        ScmBusy::Stage => crate::i18n::tr("settings.git"),
                    };
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.what_failed_arg0",
                        &[
                            (
                                "what",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&what)),
                            ),
                            (
                                "arg0",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                    &(headline(&said)),
                                )),
                            ),
                        ],
                    ));
                    self.scm_depth_after_failure(&said);
                    self.scm_set_recovery(busy, &said);
                    self.scm.notice = Some(ScmNotice {
                        kind: NoticeKind::Error,
                        text: said,
                    });
                }
            }
        }
        if current {
            self.scm_refresh_now();
            if self.scm.depth.view != super::depth::ScmView::Changes {
                self.scm_depth_refresh();
            } else if !self.scm.depth.commits.is_empty() {
                self.scm_history_refresh();
            }
        }
        self.scm_start_next();
    }

    fn scm_apply_effect(&mut self, effect: Effect, output: &str) {
        match effect {
            Effect::None => {}
            Effect::Committed => {
                self.scm.message.set_text("");
                self.scm.message.clear_history();
                self.scm.amending = false;
            }
            Effect::ReloadDiff => self.reload_diff(),
            Effect::LoadMessage => {
                self.scm.message.set_text(output.trim_end());
                self.scm.amending = true;
            }
            Effect::RestoreMessage => {
                self.scm.message.set_text(output.trim_end());
                self.scm.amending = false;
            }
        }
    }

    fn scm_timeout(&self) -> Duration {
        self.ws.shell_timeout
    }

    fn scm_op(
        &self,
        busy: ScmBusy,
        label: &str,
        steps: Vec<Step>,
        done: &str,
        effect: Effect,
    ) -> ScmOp {
        let remote = matches!(busy, ScmBusy::Push | ScmBusy::Pull | ScmBusy::Sync | ScmBusy::Fetch)
            || steps.iter().any(|s| {
                matches!(&s.kind, StepKind::Git(a) if a.first().is_some_and(|c| c == "push" || c == "pull"))
            });
        ScmOp {
            busy,
            label: label.to_owned(),
            steps,
            timeout: if remote {
                remote_timeout(self.scm_timeout())
            } else {
                self.scm_timeout()
            },
            done: done.to_owned(),
            effect,
        }
    }

    // ---- staging ---------------------------------------------------------------------------

    /// Stage one file (`git add -A -- path`, which also stages a deletion).
    pub fn scm_stage(&mut self, path: &str) {
        let steps = vec![paths_step("Stage", &["add", "-A"], vec![path.to_owned()])];
        let op = self.scm_op(
            ScmBusy::Stage,
            &format!("git add {path}"),
            steps,
            "",
            Effect::None,
        );
        self.scm_queue(op);
    }

    /// Stage every file of a section; the conflicts section marks them resolved.
    pub fn scm_stage_area(&mut self, area: ScmArea) {
        let paths = self.scm_paths_of(area);
        if paths.is_empty() {
            return;
        }
        let steps = vec![paths_step("Stage", &["add", "-A"], paths)];
        let op = self.scm_op(ScmBusy::Stage, "git add", steps, "", Effect::None);
        self.scm_queue(op);
    }

    /// Unstage one file; a rename gives back both paths.
    pub fn scm_unstage(&mut self, path: &str, old_path: Option<&str>) {
        let mut paths = vec![path.to_owned()];
        paths.extend(old_path.map(str::to_owned));
        let op = self.scm_unstage_op(paths);
        self.scm_queue(op);
    }

    pub fn scm_unstage_all(&mut self) {
        let mut paths = Vec::new();
        for entry in self.scm_entries(ScmArea::Staged) {
            paths.push(entry.path.clone());
            paths.extend(entry.old_path.clone());
        }
        if paths.is_empty() {
            return;
        }
        let op = self.scm_unstage_op(paths);
        self.scm_queue(op);
    }

    fn scm_unstage_op(&self, paths: Vec<String>) -> ScmOp {
        let has_commits = self.scm.snapshot.as_ref().is_none_or(|s| s.has_commits);
        // Before the first commit there is no `HEAD` to restore from: dropping the path from the
        // index is the unstage.
        let args: &[&str] = if has_commits {
            &["restore", "--staged"]
        } else {
            &["rm", "--cached", "-r", "-q"]
        };
        self.scm_op(
            ScmBusy::Stage,
            "git unstage",
            vec![paths_step("Unstage", args, paths)],
            "",
            Effect::None,
        )
    }

    fn scm_entries(&self, area: ScmArea) -> Vec<&ScmEntry> {
        self.scm
            .snapshot
            .as_ref()
            .map(|s| s.entries.iter().filter(|e| e.area == area).collect())
            .unwrap_or_default()
    }

    fn scm_paths_of(&self, area: ScmArea) -> Vec<String> {
        self.scm_entries(area)
            .iter()
            .map(|e| e.path.clone())
            .collect()
    }

    // ---- discarding ------------------------------------------------------------------------

    /// Ask before discarding one file.
    pub fn scm_request_discard(&mut self, area: ScmArea, path: &str) {
        self.scm.menu = None;
        let paths = vec![path.to_owned()];
        self.scm.confirm_seen.files = self.scm_file_marks(&paths);
        self.scm.confirm = Some(ScmConfirm::Discard { area, paths });
    }

    /// Ask before discarding a whole section.
    pub fn scm_request_discard_area(&mut self, area: ScmArea) {
        let paths = self.scm_paths_of(area);
        if paths.is_empty() || !matches!(area, ScmArea::Changes | ScmArea::Untracked) {
            return;
        }
        self.scm.menu = None;
        self.scm.confirm_seen.files = self.scm_file_marks(&paths);
        self.scm.confirm = Some(ScmConfirm::Discard { area, paths });
    }

    /// Size and modification time of each of `paths` in the repository now.
    pub(crate) fn scm_file_marks(&self, paths: &[String]) -> Vec<crate::git::scm::FileMark> {
        let root = self.scm_root();
        paths
            .iter()
            .map(|path| {
                let meta = std::fs::symlink_metadata(root.join(path)).ok()?;
                Some((meta.len(), meta.modified().ok()?))
            })
            .collect()
    }

    pub fn scm_cancel_confirm(&mut self) {
        self.scm.confirm = None;
    }

    /// The user confirmed: run the discard.
    pub fn scm_confirm(&mut self) {
        let Some(confirm) = self.scm.confirm.take() else {
            return;
        };
        match confirm {
            ScmConfirm::Discard { area, paths } => {
                let marks = self.scm_file_marks(&paths);
                if marks != self.scm.confirm_seen.files {
                    // Written while the question was up: ask again about what is there now.
                    self.scm.confirm_seen.files = marks;
                    self.scm.confirm = Some(ScmConfirm::Discard { area, paths });
                    self.depth_notice(
                        NoticeKind::Error,
                        crate::i18n::tr("git.depth.changed_since_confirm"),
                    );
                    return;
                }
                let (steps, done) = if area == ScmArea::Untracked {
                    (
                        vec![paths_step("Delete", &["clean", "-f", "-q"], paths.clone())],
                        crate::i18n::tr_args(
                            "state.msg.deleted_files",
                            &[("files", crate::i18n::Arg::Str(&count_label(paths.len())))],
                        ),
                    )
                } else {
                    (
                        vec![paths_step("Discard", &["restore"], paths.clone())],
                        crate::i18n::tr_args(
                            "state.msg.discarded_changes_in_files",
                            &[("files", crate::i18n::Arg::Str(&count_label(paths.len())))],
                        ),
                    )
                };
                let op = self.scm_op(
                    ScmBusy::Stage,
                    "git discard",
                    steps,
                    &done,
                    Effect::ReloadDiff,
                );
                self.scm_queue(op);
            }
            ScmConfirm::DiscardHunk { hunk } => self.discard_hunk(hunk),
        }
    }

    // ---- commit ----------------------------------------------------------------------------

    /// Why committing is not possible right now.
    pub fn scm_commit_blocker(&self) -> Option<&'static str> {
        let scm = &self.scm;
        if scm.busy.is_some() {
            return Some("Another git command is running");
        }
        if scm.conflicts() > 0 {
            return Some("Resolve the conflicts before committing");
        }
        if scm.message_text().is_empty() {
            return Some("Enter a commit message");
        }
        if !scm.amending && scm.staged_count() == 0 {
            return Some("Stage a file to commit");
        }
        None
    }

    /// Commit the staged files (or amend the last commit) with the box's message.
    pub fn scm_commit(&mut self) {
        self.scm_commit_then(&[]);
    }

    fn scm_commit_then(&mut self, then: &[Step]) {
        if let Some(reason) = self.scm_commit_blocker() {
            self.status = StatusMessage::info(crate::i18n::tr_source(reason));
            return;
        }
        let message = self.scm.message_text();
        let amend = self.scm.amending;
        let mut args = vec!["commit"];
        if amend {
            args.push("--amend");
        }
        args.push("-m");
        args.push(&message);
        let mut steps = vec![git_step("Commit", &args)];
        steps.extend(then.iter().cloned());
        let label = if amend {
            "git commit --amend"
        } else {
            "git commit"
        };
        let done = match (amend, then.is_empty()) {
            (true, true) => crate::i18n::tr("state.msg.amended_the_last_commit"),
            (true, false) => crate::i18n::tr("state.msg.amended_and_pushed"),
            (false, true) => crate::i18n::tr("state.msg.committed"),
            (false, false) => crate::i18n::tr("state.msg.committed_and_pushed"),
        };
        let busy = if then.is_empty() {
            ScmBusy::Commit
        } else {
            ScmBusy::Push
        };
        let op = self.scm_op(busy, label, steps, &done, Effect::Committed);
        self.scm_queue(op);
    }

    /// Load the last commit's message into the box and commit with `--amend`; a second call
    /// leaves amend mode.
    pub fn scm_toggle_amend(&mut self) {
        self.scm.menu = None;
        if self.scm.amending {
            self.scm.amending = false;
            self.scm.message.set_text("");
            return;
        }
        if !self.scm.snapshot.as_ref().is_some_and(|s| s.has_commits) {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.there_is_no_commit_to_amend_yet"));
            return;
        }
        let steps = vec![Step {
            label: "Read message",
            kind: StepKind::Read(strings(&["log", "-1", "--format=%B"])),
        }];
        let op = self.scm_op(
            ScmBusy::Stage,
            "git log -1",
            steps,
            "Amending the last commit",
            Effect::LoadMessage,
        );
        self.scm_queue(op);
    }

    // ---- remote ----------------------------------------------------------------------------

    fn push_steps(&self, force: bool) -> Result<Vec<Step>, &'static str> {
        // Before the panel has read the repository, plain `git push` says what is wrong itself.
        let Some(snapshot) = self.scm.snapshot.as_ref() else {
            let args: &[&str] = if force {
                &["push", "--force-with-lease"]
            } else {
                &["push"]
            };
            return Ok(vec![git_step("Push", args)]);
        };
        if snapshot.detached {
            return Err("Check out a branch before pushing");
        }
        if force {
            return Ok(vec![git_step("Push", &["push", "--force-with-lease"])]);
        }
        if snapshot.upstream.is_some() {
            return Ok(vec![git_step("Push", &["push"])]);
        }
        let remote = snapshot
            .remote
            .as_deref()
            .ok_or("This repository has no remote")?;
        Ok(vec![git_step(
            "Publish",
            &["push", "--set-upstream", remote, "HEAD"],
        )])
    }

    pub fn scm_push(&mut self, force: bool) {
        self.scm.menu = None;
        // A forced push takes a second press unless Settings turned the question off.
        if force
            && self.settings_ui().prefs().confirm_force_push
            && !self.settings_confirm(crate::settings::Confirm::ForcePush)
        {
            self.status = StatusMessage::info(crate::i18n::tr("session.undo.confirm_again"));
            return;
        }
        match self.push_steps(force) {
            Ok(steps) => {
                let published = self
                    .scm
                    .snapshot
                    .as_ref()
                    .is_some_and(|s| s.upstream.is_none() && !force);
                let done = if force {
                    crate::i18n::tr("state.msg.force_pushed_with_lease")
                } else if published {
                    crate::i18n::tr("state.msg.published_the_branch")
                } else {
                    crate::i18n::tr("state.msg.pushed")
                };
                let op = self.scm_op(ScmBusy::Push, "git push", steps, &done, Effect::None);
                self.scm_queue(op);
            }
            Err(reason) => self.scm_refuse(reason),
        }
    }

    pub fn scm_pull(&mut self) {
        self.scm.menu = None;
        let steps = vec![git_step("Pull", &["pull", "--no-edit", "--no-rebase"])];
        let op = self.scm_op(
            ScmBusy::Pull,
            "git pull",
            steps,
            &crate::i18n::tr("state.msg.pulled"),
            Effect::None,
        );
        self.scm_queue(op);
    }

    pub fn scm_fetch(&mut self) {
        self.scm.menu = None;
        let steps = vec![git_step("Fetch", &["fetch", "--all", "--prune"])];
        let op = self.scm_op(
            ScmBusy::Fetch,
            "git fetch",
            steps,
            &crate::i18n::tr("chat.tools.verb.fetch.completed"),
            Effect::None,
        );
        self.scm_queue(op);
    }

    pub fn scm_sync(&mut self) {
        self.scm.menu = None;
        let mut steps = vec![git_step("Pull", &["pull", "--no-edit", "--no-rebase"])];
        match self.push_steps(false) {
            Ok(push) => steps.extend(push),
            Err(reason) => {
                self.scm_refuse(reason);
                return;
            }
        }
        let op = self.scm_op(
            ScmBusy::Sync,
            "git pull && git push",
            steps,
            &crate::i18n::tr("state.msg.synced"),
            Effect::None,
        );
        self.scm_queue(op);
    }

    fn scm_refuse(&mut self, reason: &str) {
        let text = crate::i18n::tr_source(reason);
        self.status = StatusMessage::error(text.clone());
        self.scm.notice = Some(ScmNotice {
            kind: NoticeKind::Error,
            text,
        });
    }

    // ---- the commit button -----------------------------------------------------------------

    /// What the commit button does for the repository as it is now.
    #[must_use]
    pub fn scm_primary(&self) -> ScmPrimary {
        let scm = &self.scm;
        let make = primary;
        if let Some(busy) = scm.busy {
            let kind = match busy {
                ScmBusy::Push => PrimaryKind::Push,
                ScmBusy::Pull => PrimaryKind::Pull,
                ScmBusy::Sync => PrimaryKind::Sync,
                _ => PrimaryKind::Commit,
            };
            return ScmPrimary {
                spinning: true,
                ..make(kind, busy.label(), true, busy.label())
            };
        }
        let Some(snapshot) = scm.snapshot.as_ref() else {
            return make(PrimaryKind::Commit, "Commit", true, "No repository");
        };
        if scm.conflicts() > 0 {
            return make(
                PrimaryKind::Commit,
                "Commit",
                true,
                "Resolve the conflicts before committing",
            );
        }
        let has_message = !scm.message_text().is_empty();
        if scm.amending {
            return make(
                PrimaryKind::Amend,
                "Amend",
                !has_message,
                if has_message {
                    "Amend the last commit"
                } else {
                    "Enter a commit message"
                },
            );
        }
        if scm.staged_count() > 0 {
            return if has_message {
                make(
                    PrimaryKind::Commit,
                    "Commit",
                    false,
                    "Commit staged changes",
                )
            } else {
                make(
                    PrimaryKind::Commit,
                    "Commit",
                    true,
                    "Enter a commit message",
                )
            };
        }
        if scm.stageable() > 0 {
            return make(PrimaryKind::Stage, "Stage All", false, "Stage all changes");
        }
        if snapshot.upstream.is_none() {
            if snapshot.has_commits && snapshot.branch.is_some() && snapshot.remote.is_some() {
                return make(
                    PrimaryKind::Publish,
                    "Publish Branch",
                    false,
                    "Publish this branch to the remote",
                );
            }
            return make(PrimaryKind::Commit, "Commit", true, "Nothing to commit");
        }
        upstream_primary(snapshot)
    }

    /// Press the commit button.
    pub fn scm_primary_press(&mut self) {
        let primary = self.scm_primary();
        if primary.disabled {
            self.status = StatusMessage::info(crate::i18n::tr_source(&primary.title));
            return;
        }
        match primary.kind {
            PrimaryKind::Commit | PrimaryKind::Amend => self.scm_commit(),
            PrimaryKind::Stage => self.scm_stage_all_changes(),
            PrimaryKind::Push | PrimaryKind::Publish => self.scm_push(false),
            PrimaryKind::Pull => self.scm_pull(),
            PrimaryKind::Sync => self.scm_sync(),
        }
    }

    /// Stage everything that is not staged yet.
    pub fn scm_stage_all_changes(&mut self) {
        let mut paths = self.scm_paths_of(ScmArea::Changes);
        paths.extend(self.scm_paths_of(ScmArea::Untracked));
        if paths.is_empty() {
            return;
        }
        let op = self.scm_op(
            ScmBusy::Stage,
            "git add",
            vec![paths_step("Stage", &["add", "-A"], paths)],
            "",
            Effect::None,
        );
        self.scm_queue(op);
    }

    /// The rows of the commit button's menu.
    pub fn scm_menu_items(&self) -> Vec<ScmMenuItem> {
        let snapshot = self.scm.snapshot.as_ref();
        let blocker = self.scm_commit_blocker();
        let busy = self.scm.busy.is_some();
        let upstream = snapshot.and_then(|s| s.upstream.as_deref());
        let (ahead, behind) = snapshot.map_or((0, 0), |s| (s.ahead, s.behind));
        let commit_item = |action, label| ScmMenuItem {
            action,
            label,
            disabled: blocker.is_some(),
            status: blocker.map(crate::i18n::tr_source),
        };
        let remote_item = |action, label, disabled: bool, status: Option<String>| ScmMenuItem {
            action,
            label,
            disabled: busy || disabled,
            status,
        };
        let no_upstream = upstream.is_none();
        vec![
            commit_item(ScmAction::CommitPush, "Commit & Push"),
            commit_item(ScmAction::CommitSync, "Commit & Sync"),
            ScmMenuItem {
                action: ScmAction::Amend,
                label: if self.scm.amending {
                    "Cancel amend"
                } else {
                    "Amend last commit"
                },
                disabled: busy || !snapshot.is_some_and(|s| s.has_commits),
                status: None,
            },
            remote_item(
                ScmAction::Pull,
                "Pull",
                no_upstream,
                (behind > 0).then(|| {
                    crate::i18n::tr_args(
                        "korean.git.behind",
                        &[("n", crate::i18n::Arg::Usize(behind as usize))],
                    )
                }),
            ),
            remote_item(
                ScmAction::Push,
                "Push",
                false,
                if no_upstream {
                    Some(crate::i18n::tr("korean.git.publish"))
                } else {
                    (ahead > 0).then(|| {
                        crate::i18n::tr_args(
                            "korean.git.ahead",
                            &[("n", crate::i18n::Arg::Usize(ahead as usize))],
                        )
                    })
                },
            ),
            remote_item(ScmAction::Sync, "Sync", no_upstream, None),
            remote_item(ScmAction::Fetch, "Fetch", false, None),
            remote_item(
                ScmAction::ForcePush,
                "Force Push (with lease)",
                no_upstream,
                None,
            ),
            remote_item(
                ScmAction::Stash,
                "Stash changes",
                self.scm.stageable() == 0 && self.scm.staged_count() == 0,
                None,
            ),
            remote_item(
                ScmAction::UndoCommit,
                "Undo last commit",
                !snapshot.is_some_and(|s| s.has_commits),
                None,
            ),
            remote_item(
                ScmAction::RebaseBase,
                "Rebase onto base",
                !snapshot.is_some_and(|s| s.has_commits) || self.scm_base().is_none(),
                self.scm_base().map(str::to_owned),
            ),
            remote_item(
                ScmAction::CreatePr,
                "Create pull request…",
                !snapshot.is_some_and(|s| s.has_commits && s.branch.is_some()),
                None,
            ),
            remote_item(
                ScmAction::ForkSync,
                "Sync fork",
                !snapshot.is_some_and(|s| s.has_commits),
                None,
            ),
        ]
        .into_iter()
        .chain(
            snapshot
                .is_some_and(|s| s.root.join(".gitmodules").is_file())
                .then(|| {
                    remote_item(
                        ScmAction::UpdateSubmodules,
                        "Update submodules",
                        false,
                        None,
                    )
                }),
        )
        .collect()
    }

    /// Run an action of the commit menu.
    pub fn scm_do(&mut self, action: ScmAction) {
        self.scm.menu = None;
        match action {
            ScmAction::CommitPush => match self.push_steps(false) {
                Ok(push) => self.scm_commit_then(&push),
                Err(reason) => self.scm_refuse(reason),
            },
            ScmAction::CommitSync => {
                let mut then = vec![git_step("Pull", &["pull", "--no-edit", "--no-rebase"])];
                match self.push_steps(false) {
                    Ok(push) => then.extend(push),
                    Err(reason) => {
                        self.scm_refuse(reason);
                        return;
                    }
                }
                self.scm_commit_then(&then);
            }
            ScmAction::Amend => self.scm_toggle_amend(),
            ScmAction::Pull => self.scm_pull(),
            ScmAction::Push => self.scm_push(false),
            ScmAction::Sync => self.scm_sync(),
            ScmAction::Fetch => self.scm_fetch(),
            ScmAction::ForcePush => self.scm_push(true),
            ScmAction::Stash => self.scm_stash_push(),
            ScmAction::UndoCommit => self.scm_request_undo_commit(),
            ScmAction::RebaseBase => self.scm_rebase_onto_base(),
            ScmAction::CreatePr => self.scm_pr_open(),
            ScmAction::ForkSync => self.scm_fork_sync(),
            ScmAction::UpdateSubmodules => self.scm_submodule_update(None),
        }
    }

    /// Cmd+Enter in the commit box.
    pub fn scm_commit_shortcut(&mut self) {
        self.scm_commit();
    }

    /// Open or close a popover of the panel.
    pub fn scm_toggle_menu(&mut self, menu: super::ScmMenu) {
        if self.scm.menu == Some(menu) {
            self.scm.menu = None;
            return;
        }
        self.scm.menu = Some(menu);
        self.scm.confirm = None;
        if menu == super::ScmMenu::BaseRef {
            self.scm.filter.set_text("");
            self.scm_load_refs();
        }
    }

    /// Pick the comparison base; `None` goes back to the repository's default.
    pub fn scm_pick_base(&mut self, base: Option<String>) {
        self.scm.menu = None;
        self.scm.filter.set_text("");
        self.scm.base_pick = base;
        self.scm_refresh_now();
    }
}

fn count_label(n: usize) -> String {
    if n == 1 {
        crate::i18n::tr_args(
            "state.msg.n_file",
            &[("n", crate::i18n::Arg::Str(&crate::i18n::display_arg(&n)))],
        )
    } else {
        crate::i18n::tr_args(
            "a11y_i18n.plural.state.msg.n_files",
            &[("n", crate::i18n::Arg::Str(&crate::i18n::display_arg(&n)))],
        )
    }
}
