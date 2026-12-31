//! One task at a time in a working folder, and what a task's work comes to in git.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_common::testutil::{TestDir, git, init_repo, sh_wait_until};
use lumen_orchestration::actor::{Actor, Caller, identify};
use lumen_orchestration::model::{
    AgentConfig, GateSpec, OrchestrationConfig, Run, TaskSpec, TaskState,
};
use lumen_orchestration::{Orchestrator, Store, combined_preview};

/// Notes an overlap when another agent is inside the same folder.
const ALONE: &str = "mkdir busy 2>/dev/null || echo overlap >> overlaps; sleep 0.2; \
    echo ran >> ran; rmdir busy 2>/dev/null; true";

fn config(worker: &str) -> OrchestrationConfig {
    OrchestrationConfig {
        worker_agent: AgentConfig {
            program: "sh".to_owned(),
            args: vec!["-c".to_owned(), worker.to_owned()],
        },
        max_concurrent: 4,
        max_retries: 0,
        timeout_secs: 60,
        worker_auto_release: false,
        ..OrchestrationConfig::default()
    }
}

fn spec(id: &str, deps: &[&str]) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: id.to_owned(),
        prompt: id.to_owned(),
        deps: deps.iter().map(|dep| (*dep).to_owned()).collect(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// An engine, a data folder and a plain working folder.
fn plain(tag: &str, worker: &str) -> (TestDir, Orchestrator, PathBuf, PathBuf) {
    let dir = TestDir::new(tag);
    let (data, work) = (dir.join("data"), dir.join("work"));
    std::fs::create_dir_all(&work).expect("workspace");
    let mut orch = Orchestrator::open(&data);
    orch.save_config(config(worker)).expect("config");
    (dir, orch, data, work)
}

fn start(orch: &mut Orchestrator, work: &Path, tasks: Vec<TaskSpec>) -> String {
    orch.start_with_specs("goal", None, None, tasks, work.to_path_buf())
        .expect("run")
        .meta
        .id
}

#[test]
fn two_tasks_in_one_plain_folder_never_overlap() {
    let (_dir, mut orch, _data, work) = plain("folder-tasks", ALONE);
    let id = start(&mut orch, &work, vec![spec("a", &[]), spec("b", &[])]);
    let first = orch.tick(&id).expect("tick");
    assert_eq!(first.dispatched, ["a"]);
    let waiting = first.run.task("b").expect("b");
    assert_eq!((waiting.state, waiting.attempts), (TaskState::Ready, 0));
    assert_eq!(
        waiting.error.as_deref(),
        Some("another task works in this folder")
    );
    let run = orch.drive(&id, 60, 20, false).expect("drive");
    assert!(run.tasks.iter().all(|task| task.state == TaskState::Passed));
    assert_eq!(read(&work.join("overlaps")), "");
    assert_eq!(read(&work.join("ran")).lines().count(), 2);
}

#[test]
fn two_runs_in_one_folder_never_overlap() {
    let (_dir, mut orch, data, work) = plain("folder-runs", ALONE);
    let first = start(&mut orch, &work, vec![spec("a", &[])]);
    let mut other = Orchestrator::open(&data);
    let second = start(&mut other, &work, vec![spec("b", &[])]);
    orch.tick(&first).expect("tick");
    assert!(other.tick(&second).expect("tick").dispatched.is_empty());
    let done = |engine: &mut Orchestrator, id: &str| {
        let run = engine.drive(id, 60, 20, false).expect("drive");
        assert_eq!(run.tasks[0].state, TaskState::Passed, "{:?}", run.tasks[0]);
    };
    done(&mut orch, &first);
    done(&mut other, &second);
    assert_eq!(read(&work.join("overlaps")), "");
}

#[test]
fn a_nested_run_in_its_parents_folder_borrows_the_hold() {
    // The parent writes down its key and waits; the child run's tasks just take turns.
    let worker = &format!(
        "if [ \"$LUMEN_ORCHESTRATION_TASK_ID\" = a ]; then \
         echo \"$LUMEN_ORCHESTRATION_DISPATCH_PROOF\" > key; {}; \
         else mkdir busy 2>/dev/null || echo overlap >> overlaps; sleep 0.2; rmdir busy; fi",
        sh_wait_until("[ -f release ]")
    );
    let (_dir, mut orch, data, work) = plain("folder-nested", worker);
    let mut settings = config(worker);
    settings.max_worker_depth = 2;
    orch.save_config(settings).expect("config");
    let parent = start(&mut orch, &work, vec![spec("a", &[])]);
    orch.tick(&parent).expect("tick");
    wait_for("the key", || read(&work.join("key")).ends_with('\n'));
    let key = read(&work.join("key")).trim().to_owned();
    let Ok(Actor::Agent(agent)) = identify(&Store::new(&data), &Caller::api(Some(key))) else {
        panic!("the key names no agent");
    };
    let mut nested = Orchestrator::open(&data);
    nested.nest_under(agent);
    let child = start(&mut nested, &work, vec![spec("c", &[]), spec("d", &[])]);
    let run = nested.drive(&child, 30, 20, false).expect("the child runs");
    assert!(run.tasks.iter().all(|task| task.state == TaskState::Passed));
    assert_eq!(read(&work.join("overlaps")), "");
    std::fs::write(work.join("release"), "").expect("release");
    orch.drive(&parent, 60, 20, false).expect("parent");
}

/// A repository with one committed test and script.
fn repo(dir: &TestDir) -> PathBuf {
    let repo = dir.join("repo");
    std::fs::create_dir_all(repo.join("tests")).expect("repo");
    std::fs::write(repo.join("README.md"), "hello\n").expect("readme");
    std::fs::write(repo.join("tests/old.sh"), "true\n").expect("test");
    init_repo(&repo);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    repo
}

fn output(folder: &Path, args: &[&str]) -> String {
    let out = lumen_common::proc::git_command()
        .arg("-C")
        .arg(folder)
        .args(args)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn drive(worker: &str, tasks: Vec<TaskSpec>, dir: &TestDir) -> (Orchestrator, Run, PathBuf) {
    let repo = repo(dir);
    let mut orch = Orchestrator::open(&dir.join("data"));
    orch.save_config(config(worker)).expect("config");
    let id = orch
        .start_with_specs("goal", Some(&repo), None, tasks, repo.clone())
        .expect("run")
        .meta
        .id;
    wait_for("the first result", || {
        orch.tick(&id).expect("tick").run.tasks[0]
            .state
            .is_terminal()
    });
    orch.settle(&id).expect("settle");
    let run = orch.run(&id).expect("load");
    (orch, run, repo)
}

#[test]
fn the_result_is_a_commit_on_the_tasks_branch_and_the_users_checkout_is_untouched() {
    let dir = TestDir::new("result");
    let worker = "echo work > new.txt; echo SECRET=1 > .env; \
        git update-index --assume-unchanged README.md; echo edited > README.md";
    let (_orch, run, repo) = drive(worker, vec![spec("a", &[])], &dir);
    assert_eq!(output(&repo, &["status", "--porcelain"]), "");
    assert_eq!(read(&repo.join("README.md")), "hello\n");
    let task = &run.tasks[0];
    let result = task.result.as_ref().expect("result");
    assert_eq!(result.files, ["README.md", "new.txt"]);
    assert_eq!(result.left_out, [".env"]);
    assert_eq!((result.lines_added, result.lines_removed), (2, 1));
    let branch = output(&repo, &["rev-parse", &task.branch]);
    assert_eq!(branch.trim(), result.commit);
    let kept = output(&repo, &["for-each-ref", "refs/lumen/orchestrate"]);
    assert!(kept.contains(&result.commit), "{kept}");
}

#[test]
fn a_changed_test_holds_the_dependents_until_a_person_accepts() {
    let dir = TestDir::new("held");
    let worker = "[ \"$LUMEN_ORCHESTRATION_TASK_ID\" = a ] && rm tests/old.sh; true";
    let (mut orch, run, _repo) = drive(worker, vec![spec("a", &[]), spec("b", &["a"])], &dir);
    let result = run.tasks[0].result.as_ref().expect("result");
    assert_eq!(result.checks_changed, ["tests/old.sh"]);
    let held = run.task("b").expect("b");
    assert_eq!(held.state, TaskState::Pending);
    assert!(
        held.error
            .as_deref()
            .is_some_and(|why| why.contains("tests/old.sh")),
        "{held:?}"
    );
    orch.gate_decision(&run.meta.id, "a", true, None)
        .expect("accept");
    let run = orch.drive(&run.meta.id, 60, 20, false).expect("drive");
    assert!(run.tasks.iter().all(|task| task.state == TaskState::Passed));
}

#[test]
fn a_dependent_starts_from_its_dependencies_results() {
    let dir = TestDir::new("merged");
    let worker = "case $LUMEN_ORCHESTRATION_TASK_ID in \
        a) echo a > a.txt;; b) echo b > b.txt;; c) cat a.txt b.txt > c.txt;; esac";
    let tasks = vec![spec("a", &[]), spec("b", &[]), spec("c", &["a", "b"])];
    let (mut orch, run, _repo) = drive(worker, tasks, &dir);
    let run = orch.drive(&run.meta.id, 60, 20, false).expect("drive");
    let task = run.task("c").expect("c");
    assert_eq!(task.state, TaskState::Passed, "{task:?}");
    let result = task.result.as_ref().expect("result");
    assert_eq!(result.files, ["c.txt"]);
}

#[test]
fn added_tests_that_pass_without_the_change_are_said_to_prove_nothing() {
    let dir = TestDir::new("vacuous");
    let worker = "echo change > code.txt; echo true > tests/new.sh";
    let mut task = spec("a", &[]);
    task.gates = vec![GateSpec::Tests {
        command: ["sh", "tests/new.sh"].map(str::to_owned).to_vec(),
    }];
    let (mut orch, run, _repo) = drive(worker, vec![task], &dir);
    let run = orch.drive(&run.meta.id, 60, 20, false).expect("drive");
    let result = run.tasks[0].result.as_ref().expect("result");
    assert!(result.tests_prove_nothing, "{:?}", run.tasks[0]);
}

#[test]
fn a_merge_git_cannot_try_is_not_reported_as_no_conflict() {
    let dir = TestDir::new("unknown-conflicts");
    let repo = repo(&dir);
    let mut orch = Orchestrator::open(&dir.join("data"));
    orch.save_config(config("echo work > new.txt"))
        .expect("config");
    let id = orch
        .start_with_specs(
            "goal",
            Some(&repo),
            None,
            vec![spec("a", &[])],
            repo.clone(),
        )
        .expect("run")
        .meta
        .id;
    // The base branch is gone by the time the result is compared with it.
    git(&repo, &["branch", "-m", "elsewhere"]);
    let run = orch.drive(&id, 60, 20, false).expect("drive");
    let result = run.tasks[0].result.as_ref().expect("result");
    assert!(result.conflicts_with_base.is_empty());
    assert_eq!(result.conflicts_unknown.len(), 1, "{result:?}");
}

#[test]
fn a_dependency_conflict_blocks_until_a_retry_hands_it_to_the_tasks_agent() {
    let dir = TestDir::new("resolve");
    let worker = "case $LUMEN_ORCHESTRATION_TASK_ID in \
        a) echo from-a > README.md;; b) echo from-b > README.md;; \
        c) printf 'both\\n' > README.md;; esac";
    let tasks = vec![spec("a", &[]), spec("b", &[]), spec("c", &["a", "b"])];
    let (mut orch, run, _repo) = drive(worker, tasks, &dir);
    let id = run.meta.id;
    wait_for("the block", || {
        orch.tick(&id)
            .expect("tick")
            .run
            .task("c")
            .is_some_and(|c| c.blocked.is_some())
    });
    let run = orch.run(&id).expect("load");
    assert_eq!(run.task("c").expect("c").conflicts, ["README.md"]);
    let all = combined_preview(&run).expect("preview").expect("results");
    assert_eq!(all.commit, None);
    assert!(!all.tested);
    orch.retry(&id, "c").expect("retry");
    let run = orch.drive(&id, 60, 20, false).expect("drive");
    let task = run.task("c").expect("c");
    assert_eq!(task.state, TaskState::Passed, "{task:?}");
    let all = combined_preview(&run).expect("preview").expect("results");
    assert_eq!(all.tasks, ["c"]);
    assert!(all.tested && all.commit.is_some());
}

#[test]
fn what_waits_for_a_person_is_listed_without_loading_the_runs_again() {
    let dir = TestDir::new("waits");
    let worker = "[ \"$LUMEN_ORCHESTRATION_TASK_ID\" = a ] && rm tests/old.sh; true";
    let (mut orch, run, _repo) = drive(worker, vec![spec("a", &[]), spec("b", &["a"])], &dir);
    let store = Store::new(&dir.join("data"));
    let waits = store.person_waits();
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert_eq!(
        (waits[0].tasks.as_slice(), waits[0].budget),
        (&["a".to_owned()][..], false)
    );
    assert_eq!(store.person_waits(), waits);
    orch.gate_decision(&run.meta.id, "a", true, None)
        .expect("accept");
    assert!(store.person_waits().is_empty());
}
