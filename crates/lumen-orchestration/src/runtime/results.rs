//! A task's work in git: the commit its worktree starts from, the commit kept when it reports,
//! and what a person should know before others build on it.

use super::checks;
use super::*;
use crate::model::{MAX_RESULT_FILES, TaskResult};
use snapshot::{ChangedPath, Merge, Snapshot, SnapshotError, SnapshotRequest};

/// The longest one snapshot waits for another of the same worktree.
const SNAPSHOT_WAIT: Duration = Duration::from_secs(600);

/// What asking for a task's result came to.
#[derive(Clone, Debug, Default)]
pub(super) enum Taken {
    /// Not a task with a worktree of its own.
    #[default]
    Nothing,
    Kept(Box<TaskResult>),
    /// The agent left something that cannot be kept: its work failed.
    Work(String),
    /// Git or the disk failed.
    Broken(String),
}

/// Why a task has no worktree to start in.
pub(super) enum StartProblem {
    /// Its dependencies' results do not combine: a person has to decide.
    Conflict {
        why: String,
        files: Vec<String>,
    },
    Other(String),
}

impl From<String> for StartProblem {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

/// The words of every command the task's gates run.
fn gate_commands(task: &Task) -> Vec<&String> {
    task.gates
        .iter()
        .flat_map(|gate| match gate {
            GateSpec::Tests { command } => command.iter().collect(),
            GateSpec::Spec(spec) => spec
                .criteria
                .iter()
                .flat_map(|criterion| &criterion.check)
                .collect(),
            GateSpec::Review { .. } => Vec::new(),
        })
        .collect()
}

/// The commits a task's work builds on: its dependencies' results, else the run's base.
fn parents(run: &Run, task: &Task) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for dependency in task.deps.iter().filter_map(|id| run.task(id)) {
        if let Some(result) = &dependency.result
            && !found.iter().any(|(_, commit)| *commit == result.commit)
        {
            found.push((dependency.id.clone(), result.commit.clone()));
        }
    }
    if found.is_empty()
        && let Some(base) = &run.meta.base_commit
    {
        found.push(("the base".to_owned(), base.clone()));
    }
    found
}

/// What a task's worktree starts from.
pub(super) struct Start {
    pub(super) dir: PathBuf,
    pub(super) branch: String,
    pub(super) commit: Option<String>,
    /// Files of the start that hold conflict markers for the agent to resolve.
    pub(super) conflicts: Vec<String>,
}

/// The commit to start from, merging the dependencies' results when there are several. With
/// `resolve`, a conflict is committed with its markers for the task's agent to work out.
fn start_commit(
    dir: &Path,
    parents: &[(String, String)],
    resolve: bool,
) -> Result<(Option<String>, Vec<String>), StartProblem> {
    let Some(((first, commit), rest)) = parents.split_first() else {
        return Ok((None, Vec::new()));
    };
    let mut start = commit.clone();
    let mut joined = first.clone();
    let mut unresolved: Vec<String> = Vec::new();
    for (id, next) in rest {
        let (tree, files) =
            snapshot::merge_marked(dir, &start, next).map_err(|err| err.to_string())?;
        if !files.is_empty() {
            if !resolve {
                return Err(StartProblem::Conflict {
                    why: format!(
                        "the results of {joined} and {id} conflict in: {}. Retry the task to \
                         have its agent resolve them, or cancel it",
                        files.join(", ")
                    ),
                    files,
                });
            }
            unresolved.extend(files);
        }
        let message = format!("lumen: merge {id} into {joined}");
        start = snapshot::merge_commit(dir, &tree, &start, next, &message)
            .map_err(|err| err.to_string())?;
        joined = format!("{joined}, {id}");
    }
    unresolved.sort();
    unresolved.dedup();
    Ok((Some(start), unresolved))
}

/// The files the agent was to resolve that still hold conflict markers in `commit`.
fn still_conflicted(worktree: &Path, commit: &str, files: &[String]) -> Vec<String> {
    let marked = |text: String| text.lines().any(|line| line.starts_with("<<<<<<< "));
    files
        .iter()
        .filter(|path| snapshot::file_at(worktree, commit, path).is_some_and(marked))
        .cloned()
        .collect()
}

/// Keep the work of a task that is about to report success. It runs git over the whole
/// worktree: call it on the task's own thread.
pub(super) fn take_result(
    store: &Store,
    run_id: &str,
    task_id: &str,
) -> Result<Taken, OrchestrationError> {
    let run = store.load_run(run_id)?;
    let (Some(repo), Some(task)) = (run.meta.repo.as_deref(), run.task(task_id)) else {
        return Ok(Taken::Nothing);
    };
    let worktree = Path::new(&task.worktree);
    if task.state != TaskState::Running || task.worktree.is_empty() || !worktree.is_dir() {
        return Ok(Taken::Nothing);
    }
    // A report and the end of its agent may both ask: one snapshot of a worktree at a time.
    let turn = store.data_dir().join("orchestration/folders").join(format!(
        "{}.snapshot",
        lumen_common::hash::sha256_hex(task.worktree.as_bytes())
    ));
    let _turn = crate::store::lock_named(&turn, SNAPSHOT_WAIT)
        .map_err(|err| format!("cannot lock {}: {err}", turn.display()))?;
    let start = task.start_commit.as_deref().unwrap_or_default();
    let name = format!("{run_id}/{}", task_name(task_id));
    let taken = snapshot::snapshot(&SnapshotRequest {
        repo: Path::new(repo),
        worktree,
        start,
        branch: &task.branch,
        name: &name,
        message: &format!("lumen: result of task {task_id}"),
    });
    Ok(match taken {
        Ok(taken) if task.resolve_conflicts => {
            let left = still_conflicted(worktree, &taken.commit, &task.conflicts);
            if left.is_empty() {
                Taken::Kept(Box::new(describe(
                    &run,
                    task,
                    Path::new(repo),
                    start,
                    taken,
                )))
            } else {
                Taken::Work(format!("conflict markers are left in: {}", left.join(", ")))
            }
        }
        Ok(taken) => Taken::Kept(Box::new(describe(
            &run,
            task,
            Path::new(repo),
            start,
            taken,
        ))),
        Err(SnapshotError::Work(why)) => Taken::Work(why),
        Err(SnapshotError::Other(why)) => Taken::Broken(why),
    })
}

/// On the agent's own thread: keep its work when it reports success. A dispatch that is no
/// longer the task's running one has no say; the driver checks that again when it applies the
/// report.
pub(super) fn take_if_done(store: &Store, report: &Finished, kind: AgentKind) -> Taken {
    if !worker_report(&report.output, kind).is_ok_and(|(ok, _)| ok) {
        return Taken::Nothing;
    }
    let working = store.load_run(&report.run_id).is_ok_and(|run| {
        run.task(&report.task_id).is_some_and(|task| {
            task.dispatches.iter().any(|dispatch| {
                dispatch.id == report.dispatch_id
                    && dispatch.kind == DispatchKind::Worker
                    && dispatch.status == DispatchStatus::Running
            })
        })
    });
    if !working || store.cancel_requested(&report.run_id, &report.task_id) {
        return Taken::Nothing;
    }
    take_result(store, &report.run_id, &report.task_id)
        .unwrap_or_else(|error| Taken::Broken(error.to_string()))
}

/// Apply a worker's report together with what its work came to.
pub(super) fn report(
    run: &mut Run,
    task_id: &str,
    ok: bool,
    summary: Option<String>,
    taken: Taken,
) -> Outcome {
    let now = now_secs();
    match taken {
        Taken::Work(why) => graph::complete_worker(run, task_id, false, Some(why), now),
        Taken::Broken(why) => {
            graph::fail_task(run, task_id, &Failure::Infrastructure, &why, now);
            Outcome::Idle
        }
        Taken::Nothing => graph::complete_worker(run, task_id, ok, summary, now),
        Taken::Kept(result) => {
            if let Some(task) = run.task_mut(task_id) {
                task.result = Some(*result);
            }
            graph::complete_worker(run, task_id, ok, summary, now)
        }
    }
}

impl Orchestrator {
    /// The task's worktree, its branch and the commit it started from. A worktree that does
    /// not hold what the task now builds on is left as it is and a new one is made.
    pub(super) fn ensure_worktree(&self, run: &Run, task: &Task) -> Result<Start, StartProblem> {
        let Some(repo) = run.meta.repo.as_deref() else {
            return Ok(Start {
                dir: self.task_cwd(run, task),
                branch: String::new(),
                commit: None,
                conflicts: Vec::new(),
            });
        };
        let repo = Path::new(repo);
        let parents = parents(run, task);
        let holds = |dir: &Path, reference: &str| {
            parents
                .iter()
                .all(|(_, commit)| snapshot::is_ancestor(dir, commit, reference))
        };
        let head = |dir: &Path| snapshot::resolve_commit(dir, "HEAD").ok();
        let existing = Path::new(&task.worktree);
        // No git runs in a folder that no longer leads to the repository.
        if !task.worktree.is_empty()
            && existing.is_dir()
            && snapshot::own_git_dir(repo, existing).is_some()
            && holds(existing, "HEAD")
        {
            return Ok(Start {
                dir: existing.to_path_buf(),
                branch: task.branch.clone(),
                commit: task.start_commit.clone().or_else(|| head(existing)),
                conflicts: task.conflicts.clone(),
            });
        }
        // Merged where a dependency worked, so that its submodules' commits are found.
        let worked = task
            .deps
            .iter()
            .filter_map(|id| run.task(id))
            .map(|dependency| Path::new(&dependency.worktree))
            .find(|folder| folder.is_dir() && !folder.as_os_str().is_empty())
            .unwrap_or(repo);
        let (start, conflicts) = start_commit(worked, &parents, task.resolve_conflicts)?;
        let folder = task_name(&task.id);
        for attempt in 0..20 {
            let suffix = match attempt {
                0 => String::new(),
                more => format!("-{more}"),
            };
            let branch = if attempt == 0 && !task.branch.is_empty() {
                task.branch.clone()
            } else {
                format!("lumen-orchestrate-{}-{folder}{suffix}", run.short_id())
            };
            let reference = format!("refs/heads/{branch}");
            let kept = snapshot::resolve_commit(repo, &reference).is_ok();
            if kept && !holds(repo, &reference) {
                continue;
            }
            let spec = CreateSpec {
                name: format!("orchestrate-{}-{folder}{suffix}", run.short_id()),
                branch: branch.clone(),
                base: start
                    .clone()
                    .or_else(|| run.meta.base_branch.clone())
                    .unwrap_or_default(),
                fetch: false,
                sparse: Vec::new(),
                include_globs: Vec::new(),
                placement: Placement::default(),
                home: None,
            };
            if spec.destination(repo).is_some_and(|dest| dest.exists()) {
                continue;
            }
            let dest = worktree_scan::create_for_run(repo, &spec)
                .map_err(|err| format!("worktree create failed: {err}"))?;
            // A branch kept from before already held the task's start.
            let start = match (kept, &task.start_commit) {
                (true, Some(earlier)) => Some(earlier.clone()),
                _ => start.or_else(|| head(&dest)),
            };
            return Ok(Start {
                dir: dest,
                branch,
                commit: start,
                conflicts: if kept {
                    task.conflicts.clone()
                } else {
                    conflicts
                },
            });
        }
        Err(StartProblem::Other(
            "no free branch and folder is left for the task".to_owned(),
        ))
    }
}

/// Existing tests and check files the result changes or removes.
fn checks_changed(task: &Task, start: &str, taken: &Snapshot) -> Vec<String> {
    let commands = gate_commands(task);
    let worktree = Path::new(&task.worktree);
    let rewritten = |change: &ChangedPath| {
        change.path.ends_with(".rs")
            && snapshot::file_at(worktree, start, &change.path).is_some_and(|before| {
                let after = snapshot::file_at(worktree, &taken.commit, &change.path);
                checks::rust_tests_rewritten(&before, after.as_deref().unwrap_or_default())
            })
    };
    taken
        .changes
        .iter()
        .filter(|change| {
            // A new file a gate runs is a new test; an old one it runs was rewritten.
            let existing = change.status != 'A';
            (existing && (checks::is_test(&change.path) || rewritten(change)))
                || checks::is_check_file(&change.path, if existing { &commands } else { &[] })
        })
        .map(|change| change.path.clone())
        .collect()
}

/// Whether two results may touch the same file.
fn overlap(taken: &Snapshot, other: &TaskResult) -> bool {
    let listed = u64::try_from(other.files.len()).unwrap_or(u64::MAX);
    listed < other.file_count
        || taken
            .changes
            .iter()
            .any(|change| other.files.contains(&change.path))
}

fn describe(run: &Run, task: &Task, repo: &Path, start: &str, taken: Snapshot) -> TaskResult {
    let checks_changed = checks_changed(task, start, &taken);
    let new_tests = taken
        .changes
        .iter()
        .filter(|change| change.status == 'A' && checks::is_test(&change.path))
        .map(|change| change.path.clone())
        .collect();
    // Three answers: these files conflict, none do, or git could not say.
    let mut unknown = Vec::new();
    let mut conflicts = |what: &str, other: &str| match snapshot::merge(repo, other, &taken.commit)
    {
        Ok(Merge::Conflict(files)) => files,
        Ok(Merge::Tree(_)) => Vec::new(),
        Err(err) => {
            unknown.push(format!("{what}: {err}"));
            Vec::new()
        }
    };
    let conflicts_with_base = run
        .meta
        .base_branch
        .as_deref()
        .map(|base| conflicts(base, base))
        .unwrap_or_default();
    let mut conflicts_with = Vec::new();
    for other in &run.tasks {
        if other.id == task.id || task.deps.contains(&other.id) {
            continue;
        }
        let Some(result) = other.result.as_ref().filter(|r| overlap(&taken, r)) else {
            continue;
        };
        if !conflicts(&other.id, &result.commit).is_empty() {
            conflicts_with.push(other.id.clone());
        }
    }
    let worktree = Path::new(&task.worktree);
    // The list comes from `git status`, which would run inside a repository in the folder.
    let mut ignored = (!snapshot::holds_repositories(repo, worktree))
        .then(|| worktree_scan::ignored_losses(worktree).ok())
        .flatten()
        .unwrap_or_default();
    ignored.truncate(20);
    let (lines_added, lines_removed) =
        snapshot::line_counts(repo, start, &taken.commit).unwrap_or_default();
    TaskResult {
        lines_added,
        lines_removed,
        start: start.to_owned(),
        commit: taken.commit,
        files: taken
            .changes
            .iter()
            .take(MAX_RESULT_FILES)
            .map(|change: &ChangedPath| change.path.clone())
            .collect(),
        file_count: u64::try_from(taken.changes.len()).unwrap_or(u64::MAX),
        left_out: taken.left_out,
        ignored: ignored.iter().map(ToString::to_string).collect(),
        incomplete: taken.incomplete,
        checks_changed,
        new_tests,
        tests_prove_nothing: false,
        conflicts_with_base,
        conflicts_with,
        conflicts_unknown: unknown,
        accepted: false,
    }
}
