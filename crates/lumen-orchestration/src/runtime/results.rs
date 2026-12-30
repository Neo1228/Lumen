//! A task's work in git: the commit its worktree starts from, the commit kept when it reports,
//! and what a person should know before others build on it.

use std::fmt::Write as _;

use super::*;
use crate::model::{MAX_RESULT_FILES, TaskResult};
use snapshot::{ChangedPath, Merge, Snapshot, SnapshotError, SnapshotRequest};

/// What asking for a task's result came to.
pub(super) enum Taken {
    /// Not a task with a worktree of its own.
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
    Conflict(String),
    Other(String),
}

impl From<String> for StartProblem {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

/// Whether a changed path looks like a test.
fn is_test(path: &str) -> bool {
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
    parts
        .iter()
        .any(|part| matches!(*part, "tests" | "test" | "__tests__" | "spec"))
        || name == "tests.rs"
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || ["_test", "_tests", "_spec", "Test", "Tests"]
            .iter()
            .any(|suffix| stem.ends_with(suffix))
}

/// Whether a changed path decides what a check runs.
fn is_check_file(path: &str, commands: &[&String]) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(
        name,
        "Makefile" | "makefile" | "GNUmakefile" | "package.json" | "justfile" | "Justfile"
    ) || path == ".gitlab-ci.yml"
        || path.starts_with(".github/workflows/")
        || commands
            .iter()
            .any(|word| word.strip_prefix("./").unwrap_or(word) == path)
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

/// The commit to start from, merging the dependencies' results when there are several.
fn start_commit(repo: &Path, parents: &[(String, String)]) -> Result<Option<String>, StartProblem> {
    let Some(((first, commit), rest)) = parents.split_first() else {
        return Ok(None);
    };
    let mut start = commit.clone();
    let mut joined = first.clone();
    for (id, next) in rest {
        match snapshot::merge(repo, &start, next).map_err(|err| err.to_string())? {
            Merge::Tree(tree) => {
                let message = format!("lumen: merge {id} into {joined}");
                start = snapshot::merge_commit(repo, &tree, &start, next, &message)
                    .map_err(|err| err.to_string())?;
            }
            Merge::Conflict(files) => {
                return Err(StartProblem::Conflict(format!(
                    "the results of {joined} and {id} conflict in: {}",
                    files.join(", ")
                )));
            }
        }
        joined = format!("{joined}, {id}");
    }
    Ok(Some(start))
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
    pub(super) fn ensure_worktree(
        &self,
        run: &Run,
        task: &Task,
    ) -> Result<(PathBuf, String, Option<String>), StartProblem> {
        let Some(repo) = run.meta.repo.as_deref() else {
            return Ok((self.task_cwd(run, task), String::new(), None));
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
        if !task.worktree.is_empty() && existing.is_dir() && holds(existing, "HEAD") {
            let start = task.start_commit.clone().or_else(|| head(existing));
            return Ok((existing.to_path_buf(), task.branch.clone(), start));
        }
        let start = start_commit(repo, &parents)?;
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
            return Ok((dest, branch, start));
        }
        Err(StartProblem::Other(
            "no free branch and folder is left for the task".to_owned(),
        ))
    }

    /// Keep the work of a task that is about to report success.
    pub(super) fn take_result(
        &self,
        run_id: &str,
        task_id: &str,
    ) -> Result<Taken, OrchestrationError> {
        let run = self.store.load_run(run_id)?;
        let (Some(repo), Some(task)) = (run.meta.repo.as_deref(), run.task(task_id)) else {
            return Ok(Taken::Nothing);
        };
        let worktree = Path::new(&task.worktree);
        if task.state != TaskState::Running || task.worktree.is_empty() || !worktree.is_dir() {
            return Ok(Taken::Nothing);
        }
        let start = task.start_commit.as_deref().unwrap_or_default();
        let name = format!("{run_id}/{}", task_name(task_id));
        let taken = snapshot::snapshot(&SnapshotRequest {
            worktree,
            start,
            branch: &task.branch,
            name: &name,
            message: &format!("lumen: result of task {task_id}"),
        });
        Ok(match taken {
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

    /// What the prompt says about the results the task builds on.
    pub(super) fn dependency_results(run: &Run, task: &Task) -> String {
        let mut text = String::new();
        for dependency in task.deps.iter().filter_map(|id| run.task(id)) {
            let Some(result) = &dependency.result else {
                continue;
            };
            let shown: Vec<&str> = result.files.iter().take(30).map(String::as_str).collect();
            let _ = writeln!(
                text,
                "\nTask {} finished: {}\nIts branch: {} ({} files changed: {})",
                dependency.id,
                dependency.summary.as_deref().unwrap_or_default(),
                dependency.branch,
                result.file_count,
                shown.join(", "),
            );
            if !result.ignored.is_empty() {
                let _ = writeln!(
                    text,
                    "Ignored files it left in {}, which your folder does not have: {}",
                    dependency.worktree,
                    result.ignored.join(", ")
                );
            }
        }
        text
    }
}

fn describe(run: &Run, task: &Task, repo: &Path, start: &str, taken: Snapshot) -> TaskResult {
    let commands = gate_commands(task);
    let checks_changed = taken
        .changes
        .iter()
        .filter(|change| {
            // A new file a gate runs is a new test; an old one it runs was rewritten.
            let existing = change.status != 'A';
            (existing && is_test(&change.path))
                || is_check_file(&change.path, if existing { &commands } else { &[] })
        })
        .map(|change| change.path.clone())
        .collect();
    let new_tests = taken
        .changes
        .iter()
        .filter(|change| change.status == 'A' && is_test(&change.path))
        .map(|change| change.path.clone())
        .collect();
    let conflicts = |other: &str| match snapshot::merge(repo, other, &taken.commit) {
        Ok(Merge::Conflict(files)) => files,
        _ => Vec::new(),
    };
    let conflicts_with_base = run
        .meta
        .base_branch
        .as_deref()
        .map(&conflicts)
        .unwrap_or_default();
    let conflicts_with = run
        .tasks
        .iter()
        .filter(|other| other.id != task.id && !task.deps.contains(&other.id))
        .filter(|other| {
            other
                .result
                .as_ref()
                .is_some_and(|result| !conflicts(&result.commit).is_empty())
        })
        .map(|other| other.id.clone())
        .collect();
    let mut ignored = worktree_scan::ignored_losses(Path::new(&task.worktree)).unwrap_or_default();
    ignored.truncate(20);
    TaskResult {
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
        accepted: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_and_check_files_are_told_from_the_rest() {
        for path in [
            "tests/a.rs",
            "src/tests.rs",
            "web/a.test.ts",
            "test_a.py",
            "FooTest.java",
            "pkg/a_test.go",
        ] {
            assert!(is_test(path), "{path}");
        }
        for path in ["src/a.rs", "latest.py", "docs/testing.md"] {
            assert!(!is_test(path), "{path}");
        }
        let script = "./check.sh".to_owned();
        assert!(is_check_file("check.sh", &[&script]));
        assert!(is_check_file("web/package.json", &[]));
        assert!(!is_check_file("src/main.rs", &[&script]));
    }
}
