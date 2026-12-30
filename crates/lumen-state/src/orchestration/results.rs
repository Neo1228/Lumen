//! What a person does with a run's results: release a held result's dependents or cancel them,
//! apply the combined work to their files and undo it, and see that a run was interrupted.

use std::path::Path;
use std::thread::JoinHandle;

use lumen_orchestration::model::{DispatchStatus, Run, RunState, Task, TaskState};
use lumen_orchestration::store::Store;
use lumen_orchestration::{Combined, combined_preview};
use lumen_workspace::worktree_scan::apply::{self as checkout, Refused};

use crate::status::StatusMessage;
use crate::{DiffSource, State};

/// Seconds without output before a running task says it is silent.
const SILENT_AFTER: u64 = 300;
/// Paths named in one refusal.
const NAMED: usize = 5;

/// Why the results were not applied or taken back. Nothing in the user's files has changed.
#[derive(Debug)]
enum Refusal {
    /// The run records no repository or no commit it started from.
    NoBase,
    /// Two results do not combine.
    Conflict(Vec<String>),
    Git(Refused),
}

impl Refusal {
    fn failed(error: impl std::fmt::Display) -> Self {
        Self::Git(Refused::Failed(error.to_string()))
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
            Self::Git(Refused::Nothing) => lumen_i18n::tr("orchestration.apply.nothing"),
            Self::Conflict(files) => with("orchestration.apply.conflict", "files", &listed(files)),
            Self::Git(Refused::Differs(why)) => with("orchestration.apply.differs", "why", why),
            Self::Git(Refused::Edited(files)) => {
                with("orchestration.apply.edited", "files", &listed(files))
            }
            Self::Git(Refused::Failed(why)) => with("orchestration.apply.failed", "why", why),
        }
    }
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
    /// The runs that wait for a person, as their inbox target and repository.
    pub(super) waiting: Vec<(String, String)>,
    /// The task whose row is opened into its card.
    open: Option<String>,
    /// The shown run is unfinished and no process drives it.
    pub(super) interrupted: bool,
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

/// Put the run's combined work into the files of its repository. The count of changed files.
fn apply(data_dir: &Path, run_id: &str) -> Result<usize, Refusal> {
    let store = Store::new(data_dir);
    let run = store.load_run(run_id).map_err(Refusal::failed)?;
    let (Some(repo), Some(base)) = (&run.meta.repo, &run.meta.base_commit) else {
        return Err(Refusal::NoBase);
    };
    let combined = combined_preview(&run)
        .map_err(Refusal::failed)?
        .ok_or(Refusal::Git(Refused::Nothing))?;
    if let Some((_, files)) = combined.conflict {
        return Err(Refusal::Conflict(files));
    }
    let tip = combined.commit.ok_or(Refusal::Git(Refused::Nothing))?;
    let keep = store.run_dir(run_id).map_err(Refusal::failed)?;
    checkout::apply(Path::new(repo), base, &tip, &keep).map_err(Refusal::Git)
}

/// Take an apply back, unless a file it changed was edited since.
fn undo(data_dir: &Path, run_id: &str) -> Result<usize, Refusal> {
    let keep = Store::new(data_dir)
        .run_dir(run_id)
        .map_err(Refusal::failed)?;
    checkout::undo(&keep).map_err(Refusal::Git)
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
                    store.run_dir(id).is_ok_and(|dir| checkout::can_undo(&dir)),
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
        results.job.is_some()
            || results.preview_job.is_some()
            || self.fleet.orchestration.start.busy()
    }

    /// Show what changed between two commits of the run in the app's diff viewer, every file.
    pub fn orchestration_review(&mut self, from: &str, to: &str) {
        let range = DiffSource::Range {
            from: from.to_owned(),
            to: to.to_owned(),
        };
        // The viewer reads the open project.
        let here = self.orchestration_view_run().is_some_and(|run| {
            let canonical = |path: &Path| lumen_common::paths::canonicalize(path).ok();
            let repo = run
                .meta
                .repo
                .as_deref()
                .and_then(|repo| canonical(Path::new(repo)));
            repo.zip(canonical(&self.ws.cwd))
                .is_some_and(|(repo, cwd)| cwd.starts_with(repo))
        });
        if !here {
            self.status = StatusMessage::info(lumen_i18n::tr("orchestration.review.other_project"));
            return;
        }
        self.drop_page();
        // A panel last read for another workspace resets on its next read, which would drop
        // the diff opened here.
        self.scm_refresh();
        self.open_diff_for("", None, DiffSource::All(Box::new(range)), None);
    }

    /// What to compare to read the combined preview: the run's base and the joined commit.
    #[must_use]
    pub fn orchestration_preview_range(&self) -> Option<(String, String)> {
        let base = self.orchestration_view_run()?.meta.base_commit.clone()?;
        let tip = self.orchestration_preview()?.ok()?.commit.clone()?;
        Some((base, tip))
    }

    /// Show the run `id` on the page.
    pub(crate) fn open_orchestration_run(&mut self, id: &str) {
        self.fleet.orchestration.selected = Some(id.to_owned());
        self.open_orchestration_page();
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

    /// Minutes the agent at work on `task` has said nothing, from [`SILENT_AFTER`] on.
    #[must_use]
    pub fn orchestration_silent_minutes(&self, task: &Task) -> Option<u64> {
        let heard = task
            .dispatches
            .iter()
            .filter(|dispatch| dispatch.status == DispatchStatus::Running)
            .filter_map(|dispatch| dispatch.heard_at)
            .max()?;
        let quiet = lumen_orchestration::now_secs().saturating_sub(heard);
        (quiet >= SILENT_AFTER).then_some(quiet / 60)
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
        self.orchestration_finish_start();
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
