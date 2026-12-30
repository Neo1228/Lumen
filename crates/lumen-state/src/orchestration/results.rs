//! What a person does with a run's results: release a held result's dependents or cancel them,
//! apply the combined work to their files and undo it, and see that a run was interrupted.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use lumen_common::hash::sha256_hex;
use lumen_common::proc::engine_git;
use lumen_orchestration::model::{Run, RunState, Task, TaskState};
use lumen_orchestration::store::Store;
use lumen_orchestration::{Combined, combined_preview};
use lumen_workspace::worktree_scan::snapshot;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

/// The patch and the record of an apply that can still be undone, in the run's folder.
const PATCH: &str = "applied.patch";
const RECORD: &str = "applied.json";
/// Paths named in one refusal.
const NAMED: usize = 5;

/// Why the results were not applied or taken back. Nothing in the user's files has changed.
#[derive(Debug)]
enum Refusal {
    /// The run records no repository or no commit it started from.
    NoBase,
    /// The finished tasks changed no file.
    Nothing,
    /// Two results do not combine.
    Conflict(Vec<String>),
    /// `git apply --check` refused: the files no longer match what the patch expects.
    Differs(String),
    /// Files changed after the apply.
    Edited(Vec<String>),
    Failed(String),
}

impl Refusal {
    fn from_error(error: impl std::fmt::Display) -> Self {
        Self::Failed(error.to_string())
    }

    fn message(&self) -> String {
        let listed = |paths: &[String]| {
            paths
                .iter()
                .take(NAMED)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };
        let with = |key: &str, name: &str, value: &str| {
            lumen_i18n::tr_args(key, &[(name, lumen_i18n::Arg::Str(value))])
        };
        match self {
            Self::NoBase => lumen_i18n::tr("orchestration.apply.no_base"),
            Self::Nothing => lumen_i18n::tr("orchestration.apply.nothing"),
            Self::Conflict(files) => with("orchestration.apply.conflict", "files", &listed(files)),
            Self::Differs(why) => with("orchestration.apply.differs", "why", why),
            Self::Edited(files) => with("orchestration.apply.edited", "files", &listed(files)),
            Self::Failed(why) => with("orchestration.apply.failed", "why", why),
        }
    }
}

/// What the applied files looked like right after, so an undo can tell a later edit.
#[derive(Debug, Serialize, Deserialize)]
struct Applied {
    root: PathBuf,
    /// Path from the root and the hash of its content; `None` for a removed file.
    files: Vec<(String, Option<String>)>,
}

/// A combined preview being merged.
type PreviewThread = JoinHandle<Result<Option<Combined>, String>>;

/// The dashboard's results state.
#[derive(Debug, Default)]
pub(crate) struct ResultsUi {
    /// The apply or undo running off the UI thread: `true` for an undo.
    job: Option<(bool, JoinHandle<Result<usize, Refusal>>)>,
    /// The shown run's results are in the user's files.
    applied: bool,
    /// The combined preview of the results named by its key.
    pub(super) preview: Option<(String, Result<Combined, String>)>,
    /// The preview being merged off the UI thread.
    preview_job: Option<(String, PreviewThread)>,
    /// The task whose row is opened into its card.
    open: Option<String>,
    /// The shown run is unfinished and no process drives it.
    pub(super) interrupted: bool,
}

fn git(dir: &Path, args: &[&str]) -> Result<(bool, String), Refusal> {
    let out = engine_git()
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(Refusal::from_error)?;
    let text = if out.status.success() {
        out.stdout
    } else {
        out.stderr
    };
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&text).trim().to_owned(),
    ))
}

fn git_ok(dir: &Path, args: &[&str]) -> Result<String, Refusal> {
    match git(dir, args)? {
        (true, out) => Ok(out),
        (false, why) => Err(Refusal::Failed(why)),
    }
}

/// What names the results of an ended run; `None` while it runs or changed nothing.
fn preview_key(run: &Run) -> Option<String> {
    if run.state == RunState::Running || run.meta.base_commit.is_none() {
        return None;
    }
    let commits: Vec<&str> = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Passed)
        .filter_map(|task| task.result.as_ref())
        .filter(|result| !result.commit.is_empty() && result.commit != result.start)
        .map(|result| result.commit.as_str())
        .collect();
    (!commits.is_empty()).then(|| format!("{} {}", run.meta.id, commits.join(" ")))
}

fn content_hash(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let bytes = if meta.is_symlink() {
        std::fs::read_link(path)
            .ok()?
            .into_os_string()
            .into_encoded_bytes()
    } else if meta.is_file() {
        std::fs::read(path).ok()?
    } else {
        return None;
    };
    Some(sha256_hex(&bytes))
}

/// `git apply` of `patch` at `root`, forwards or backwards, only after its own check passed.
/// Plain: never `--3way`, which writes into the user's index.
fn apply_patch(root: &Path, patch: &Path, reverse: bool) -> Result<(), Refusal> {
    let patch = patch.to_string_lossy();
    let mut args = vec!["apply", "--whitespace=nowarn"];
    if reverse {
        args.push("--reverse");
    }
    let mut check = args.clone();
    check.extend(["--check", &patch]);
    if let (false, why) = git(root, &check)? {
        return Err(Refusal::Differs(why));
    }
    args.push(&patch);
    git_ok(root, &args).map(drop)
}

/// Put the run's combined work into the files of its repository. The count of changed files.
fn apply(data_dir: &Path, run_id: &str) -> Result<usize, Refusal> {
    let store = Store::new(data_dir);
    let run = store.load_run(run_id).map_err(Refusal::from_error)?;
    let (Some(repo), Some(base)) = (&run.meta.repo, &run.meta.base_commit) else {
        return Err(Refusal::NoBase);
    };
    let root = PathBuf::from(git_ok(Path::new(repo), &["rev-parse", "--show-toplevel"])?);
    let combined = combined_preview(&run)
        .map_err(Refusal::from_error)?
        .ok_or(Refusal::Nothing)?;
    if let Some((_, files)) = combined.conflict {
        return Err(Refusal::Conflict(files));
    }
    let tip = combined.commit.ok_or(Refusal::Nothing)?;
    let dir = store.run_dir(run_id).map_err(Refusal::from_error)?;
    let patch = dir.join(PATCH);
    let output = format!("--output={}", patch.display());
    git_ok(
        &root,
        &[
            "diff-tree",
            "-r",
            "-p",
            "--binary",
            "--full-index",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            &output,
            base,
            &tip,
        ],
    )?;
    let files = snapshot::changes(&root, base, &tip).map_err(Refusal::from_error)?;
    if files.is_empty() {
        return Err(Refusal::Nothing);
    }
    apply_patch(&root, &patch, false)?;
    let applied = Applied {
        files: files
            .into_iter()
            .map(|file| {
                let hash = content_hash(&root.join(&file.path));
                (file.path, hash)
            })
            .collect(),
        root,
    };
    let record = serde_json::to_vec(&applied).map_err(Refusal::from_error)?;
    std::fs::write(dir.join(RECORD), record).map_err(Refusal::from_error)?;
    Ok(applied.files.len())
}

/// Take an apply back, unless a file it changed was edited since.
fn undo(data_dir: &Path, run_id: &str) -> Result<usize, Refusal> {
    let dir = Store::new(data_dir)
        .run_dir(run_id)
        .map_err(Refusal::from_error)?;
    let record = std::fs::read(dir.join(RECORD)).map_err(Refusal::from_error)?;
    let applied: Applied = serde_json::from_slice(&record).map_err(Refusal::from_error)?;
    let edited: Vec<String> = applied
        .files
        .iter()
        .filter(|(path, hash)| content_hash(&applied.root.join(path)) != *hash)
        .map(|(path, _)| path.clone())
        .collect();
    if !edited.is_empty() {
        return Err(Refusal::Edited(edited));
    }
    apply_patch(&applied.root, &dir.join(PATCH), true)?;
    std::fs::remove_file(dir.join(RECORD)).map_err(Refusal::from_error)?;
    Ok(applied.files.len())
}

/// Unfinished tasks of `run` that wait for `task`, directly or through one another.
fn dependents<'a>(run: &'a Run, task: &str) -> Vec<&'a Task> {
    let mut ids = vec![task];
    let mut found: Vec<&Task> = Vec::new();
    let mut next = 0;
    while let Some(id) = ids.get(next).copied() {
        next += 1;
        for waiting in &run.tasks {
            if !waiting.state.is_terminal()
                && waiting.deps.iter().any(|dep| dep == id)
                && !ids.contains(&waiting.id.as_str())
            {
                ids.push(&waiting.id);
                found.push(waiting);
            }
        }
    }
    found
}

/// Whether `task` waits for a person because the results it builds on conflict.
#[must_use]
pub fn orchestration_conflicted(task: &Task) -> bool {
    matches!(task.state, TaskState::Pending | TaskState::Ready)
        && task.blocked.is_some()
        && !task.conflicts.is_empty()
}

/// Whether `task` passed with a result that keeps an unfinished task from starting.
#[must_use]
pub fn orchestration_holds(run: &Run, task: &Task) -> bool {
    task.state == TaskState::Passed
        && task
            .result
            .as_ref()
            .is_some_and(|result| result.holds().is_some())
        && run
            .tasks
            .iter()
            .any(|waiting| !waiting.state.is_terminal() && waiting.deps.contains(&task.id))
}

impl State {
    /// Refresh what the dashboard cannot read from the run itself. Called with each reload.
    pub(super) fn orchestration_note_run(&mut self) {
        let store = Store::new(self.data_dir());
        let (applied, interrupted) = match self.fleet.orchestration.run.as_ref() {
            Some(run) => {
                let id = &run.meta.id;
                (
                    store
                        .run_dir(id)
                        .is_ok_and(|dir| dir.join(RECORD).is_file()),
                    run.state == RunState::Running
                        && !run.read_only
                        && !self.orchestration_driving(id)
                        && !self.fleet.orchestration.resumes.contains_key(id)
                        && !store.driver_held(id),
                )
            }
            None => (false, false),
        };
        self.fleet.orchestration.results.applied = applied;
        self.fleet.orchestration.results.interrupted = interrupted;
        self.orchestration_start_preview();
    }

    /// Merge the shown run's results off this thread, once per set of results.
    fn orchestration_start_preview(&mut self) {
        let results = &self.fleet.orchestration.results;
        let run = self.fleet.orchestration.run.as_ref();
        let Some((run, key)) = run.and_then(|run| Some((run, preview_key(run)?))) else {
            return;
        };
        let known = results.preview.as_ref().is_some_and(|(of, _)| *of == key);
        if known || results.preview_job.is_some() {
            return;
        }
        let run = run.clone();
        let thread =
            std::thread::spawn(move || combined_preview(&run).map_err(|err| err.to_string()));
        self.fleet.orchestration.results.preview_job = Some((key, thread));
    }

    /// The shown run's combined preview, once merged.
    #[must_use]
    pub fn orchestration_preview(&self) -> Option<Result<&Combined, &str>> {
        let key = preview_key(self.orchestration_view_run()?)?;
        let (of, preview) = self.fleet.orchestration.results.preview.as_ref()?;
        (*of == key).then(|| preview.as_ref().map_err(String::as_str))
    }

    /// Whether a preview, an apply or an undo is under way.
    pub(super) fn orchestration_results_busy(&self) -> bool {
        let results = &self.fleet.orchestration.results;
        results.job.is_some() || results.preview_job.is_some()
    }

    /// Open the row of `task` into its card, or close it.
    pub fn orchestration_toggle_task(&mut self, task: &str) {
        let open = &mut self.fleet.orchestration.results.open;
        *open = (open.as_deref() != Some(task)).then(|| task.to_owned());
    }

    /// Whether the row of `task` is opened.
    #[must_use]
    pub fn orchestration_task_open(&self, task: &str) -> bool {
        self.fleet.orchestration.results.open.as_deref() == Some(task)
    }

    /// How long `task` has been at work, or took once ended. `None` before its first agent.
    #[must_use]
    pub fn orchestration_age(&self, task: &Task) -> Option<String> {
        let started = task
            .dispatches
            .iter()
            .map(|dispatch| dispatch.started_at)
            .min()?;
        let ended = task
            .state
            .is_terminal()
            .then(|| task.dispatches.iter().filter_map(|d| d.finished_at).max())
            .flatten();
        let until = ended.unwrap_or_else(lumen_orchestration::now_secs);
        Some(crate::goal_check::elapsed_text(
            until.saturating_sub(started),
        ))
    }

    /// Whether the shown run stopped with work left and nothing is carrying it on.
    #[must_use]
    pub fn orchestration_interrupted(&self) -> bool {
        self.fleet.orchestration.results.interrupted
    }

    /// Whether the shown run's results are in the user's files, to be undone.
    #[must_use]
    pub fn orchestration_applied(&self) -> bool {
        self.fleet.orchestration.results.applied
    }

    /// Whether an apply or an undo is under way.
    #[must_use]
    pub fn orchestration_applying(&self) -> bool {
        self.fleet.orchestration.results.job.is_some()
    }

    /// Apply the shown run's results to the user's files, or take them back, off this thread.
    pub fn orchestration_apply(&mut self, reverse: bool) {
        let Some(run) = self.orchestration_view_run() else {
            return;
        };
        if self.orchestration_applying() {
            return;
        }
        let id = run.meta.id.clone();
        let dir = self.data_dir().to_path_buf();
        let thread = std::thread::spawn(move || {
            if reverse {
                undo(&dir, &id)
            } else {
                apply(&dir, &id)
            }
        });
        self.fleet.orchestration.results.job = Some((reverse, thread));
    }

    /// Say what a finished apply or undo did.
    pub(super) fn orchestration_finish_results(&mut self) {
        self.orchestration_finish_preview();
        self.orchestration_finish_apply();
    }

    fn orchestration_finish_preview(&mut self) {
        let results = &mut self.fleet.orchestration.results;
        if !results
            .preview_job
            .as_ref()
            .is_some_and(|(_, thread)| thread.is_finished())
        {
            return;
        }
        // A thread that panicked has no preview to show; the next reload asks again.
        if let Some((key, thread)) = results.preview_job.take()
            && let Ok(preview) = thread.join()
            && let Some(preview) = preview.transpose()
        {
            results.preview = Some((key, preview));
        }
    }

    fn orchestration_finish_apply(&mut self) {
        if !self
            .fleet
            .orchestration
            .results
            .job
            .as_ref()
            .is_some_and(|(_, thread)| thread.is_finished())
        {
            return;
        }
        let Some((reverse, thread)) = self.fleet.orchestration.results.job.take() else {
            return;
        };
        // A thread that panicked changed nothing worth reporting beyond its end.
        let Ok(done) = thread.join() else {
            return;
        };
        self.status = match done {
            Ok(files) => {
                let key = if reverse {
                    "orchestration.apply.undone"
                } else {
                    "orchestration.apply.done"
                };
                StatusMessage::success(lumen_i18n::tr_args(
                    key,
                    &[("n", lumen_i18n::Arg::Usize(files))],
                ))
            }
            Err(refusal) => StatusMessage::error(refusal.message()),
        };
    }

    /// Cancel every unfinished task that waits for `task`, which keeps a held result out of the
    /// rest of the run. The first press only arms the button.
    pub fn orchestration_cancel_dependents(&mut self, task: &str) {
        let Some(run) = self.orchestration_view_run() else {
            return;
        };
        let id = run.meta.id.clone();
        let waiting: Vec<String> = dependents(run, task).iter().map(|t| t.id.clone()).collect();
        if !self.orchestration_dependents_armed(task) {
            self.fleet.orchestration.cancel_armed = Some(format!("{id}/{task}"));
            return;
        }
        self.fleet.orchestration.cancel_armed = None;
        for dependent in waiting {
            if let Err(err) = self.orchestration_engine().cancel(&id, Some(&dependent)) {
                self.status = StatusMessage::error(err.to_string());
                break;
            }
        }
        self.orchestration_refresh();
    }

    /// True while "cancel the waiting tasks" of `task` waits for its second press.
    #[must_use]
    pub fn orchestration_dependents_armed(&self, task: &str) -> bool {
        self.fleet
            .orchestration
            .cancel_armed
            .as_deref()
            .zip(self.orchestration_view_run())
            .is_some_and(|(armed, run)| {
                armed
                    .strip_prefix(run.meta.id.as_str())
                    .and_then(|rest| rest.strip_prefix('/'))
                    == Some(task)
            })
    }
}

#[cfg(test)]
#[path = "results_tests.rs"]
mod tests;
