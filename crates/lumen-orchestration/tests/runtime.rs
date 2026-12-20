//! End-to-end runtime tests with fake agent CLIs (POSIX shell scripts on PATH or absolute).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::field_reassign_with_default,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use lumen_orchestration::Orchestrator;
use lumen_orchestration::model::{AgentConfig, GateSpec, OrchestrationConfig, TaskSpec, TaskState};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "lumen-orch-rt-{tag}-{}-{counter}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
    let mut perms = std::fs::metadata(&path).expect("meta").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).expect("chmod");
    path
}

fn spec(id: &str, deps: &[&str]) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: format!("Task {id}"),
        prompt: format!("Do {id}"),
        deps: deps.iter().map(|dep| (*dep).to_owned()).collect(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    }
}

fn config(worker: &Path) -> OrchestrationConfig {
    OrchestrationConfig {
        worker_agent: AgentConfig {
            program: worker.to_string_lossy().into_owned(),
            args: Vec::new(),
        },
        max_concurrent: 2,
        max_retries: 0,
        timeout_secs: 30,
        ..OrchestrationConfig::default()
    }
}

#[test]
fn dispatches_tasks_in_dependency_order_and_collects_results() {
    let dir = TempDir::new("dispatch");
    let log = dir.0.join("agent.log");
    let worker = script(
        &dir.0,
        "fake-worker",
        &format!(
            "echo \"$LUMEN_ORCHESTRATION_TASK_ID|$LUMEN_ORCHESTRATION_ROLE|$LUMEN_ORCHESTRATION_WORKTREE\" >> \"{}\"\necho '{{\"status\":\"ok\",\"summary\":\"finished '\"$LUMEN_ORCHESTRATION_TASK_ID\"'\"}}'",
            log.display()
        ),
    );
    let mut orch = Orchestrator::open(&dir.0);
    orch.save_config(config(&worker)).expect("save config");
    let workspace = dir.0.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let run = orch
        .start_with_specs(
            "ship it",
            None,
            None,
            vec![spec("first", &[]), spec("second", &["first"])],
            workspace,
        )
        .expect("run");
    let run_id = run.meta.id.clone();
    let done = orch.drive(&run_id, 15, 20, false).expect("drive");
    assert_eq!(done.tasks.len(), 2);
    for task in &done.tasks {
        assert_eq!(task.state, TaskState::Passed, "{task:?}");
        assert_eq!(task.attempts, 1);
        assert!(
            task.summary
                .as_deref()
                .is_some_and(|text| text.contains("finished"))
        );
    }
    let lines = std::fs::read_to_string(&log).expect("log");
    let first_pos = lines.find("first|worker|").expect("first ran");
    let second_pos = lines.find("second|worker|").expect("second ran");
    assert!(
        first_pos < second_pos,
        "second task ran before dependency:\n{lines}"
    );
}

#[test]
fn tests_gate_command_failure_retries_then_fails() {
    let dir = TempDir::new("gate-tests");
    let worker = script(
        &dir.0,
        "fake-worker",
        "echo '{\"status\":\"ok\",\"summary\":\"ok\"}'",
    );
    let mut orch = Orchestrator::open(&dir.0);
    let mut cfg = config(&worker);
    cfg.max_retries = 1;
    orch.save_config(cfg).expect("config");
    let mut task = spec("gated", &[]);
    task.gates = vec![GateSpec::Tests {
        command: vec!["false".to_owned()],
    }];
    let run = orch
        .start_with_specs("goal", None, None, vec![task], dir.0.clone())
        .expect("run");
    let run_id = run.meta.id.clone();
    let done = orch.drive(&run_id, 15, 20, false).expect("drive");
    let task = done.task("gated").expect("task");
    assert_eq!(task.state, TaskState::Failed);
    assert_eq!(task.attempts, 2);
    assert!(
        task.error
            .as_deref()
            .is_some_and(|err| err.contains("tests gate failed"))
    );

    // Passing command lets the task pass.
    let mut passing = spec("gated", &[]);
    passing.gates = vec![GateSpec::Tests {
        command: vec!["true".to_owned()],
    }];
    let run = orch
        .start_with_specs("goal", None, None, vec![passing], dir.0.clone())
        .expect("run");
    let done = orch
        .drive(&run.meta.id, 15, 20, false)
        .expect("drive passing");
    assert_eq!(
        done.task("gated").map(|task| task.state),
        Some(TaskState::Passed)
    );
}

#[test]
fn review_gate_spawns_reviewer_and_approval_passes_task() {
    let dir = TempDir::new("gate-review");
    let log = dir.0.join("review.log");
    let worker = script(
        &dir.0,
        "fake-worker",
        "echo '{\"status\":\"ok\",\"summary\":\"implemented\"}'",
    );
    let reviewer = script(
        &dir.0,
        "fake-reviewer",
        &format!(
            "echo \"$LUMEN_ORCHESTRATION_ROLE $LUMEN_PROMPT\" >> \"{}\"\necho '{{\"approved\":true,\"summary\":\"looks good\"}}'",
            log.display()
        ),
    );
    let mut orch = Orchestrator::open(&dir.0);
    let mut cfg = config(&worker);
    cfg.reviewer_agent = AgentConfig {
        program: reviewer.to_string_lossy().into_owned(),
        args: Vec::new(),
    };
    orch.save_config(cfg).expect("config");
    let mut task = spec("reviewed", &[]);
    task.gates = vec![GateSpec::default_review()];
    let run = orch
        .start_with_specs("goal", None, None, vec![task], dir.0.clone())
        .expect("run");
    let done = orch.drive(&run.meta.id, 15, 20, false).expect("drive");
    let task = done.task("reviewed").expect("task");
    assert_eq!(task.state, TaskState::Passed, "{task:?}");
    assert_eq!(task.attempts, 1);
    let log = std::fs::read_to_string(&log).expect("review log");
    assert!(log.contains("reviewer "), "{log}");
    assert!(log.contains("implemented"), "{log}");
}

#[test]
fn rejected_review_without_retries_fails_task() {
    let dir = TempDir::new("gate-reject");
    let worker = script(
        &dir.0,
        "fake-worker",
        "echo '{\"status\":\"ok\",\"summary\":\"implemented\"}'",
    );
    let reviewer = script(
        &dir.0,
        "fake-reviewer",
        "echo '{\"approved\":false,\"summary\":\"missing tests\"}'",
    );
    let mut orch = Orchestrator::open(&dir.0);
    let mut cfg = config(&worker);
    cfg.reviewer_agent = AgentConfig {
        program: reviewer.to_string_lossy().into_owned(),
        args: Vec::new(),
    };
    orch.save_config(cfg).expect("config");
    let mut task = spec("reviewed", &[]);
    task.gates = vec![GateSpec::default_review()];
    let run = orch
        .start_with_specs("goal", None, None, vec![task], dir.0.clone())
        .expect("run");
    let done = orch.drive(&run.meta.id, 15, 20, false).expect("drive");
    let task = done.task("reviewed").expect("task");
    assert_eq!(task.state, TaskState::Failed);
    assert!(
        task.gate_output
            .as_deref()
            .is_some_and(|out| out.contains("missing tests"))
    );
}

#[test]
fn worker_timeout_fails_task() {
    let dir = TempDir::new("timeout");
    let worker = script(&dir.0, "fake-worker", "sleep 5\necho '{\"status\":\"ok\"}'");
    let mut orch = Orchestrator::open(&dir.0);
    orch.save_config(config(&worker)).expect("config");
    let mut task = spec("slow", &[]);
    task.timeout_secs = Some(1);
    task.max_retries = Some(0);
    let run = orch
        .start_with_specs("goal", None, None, vec![task], dir.0.clone())
        .expect("run");
    let done = orch.drive(&run.meta.id, 15, 20, false).expect("drive");
    let task = done.task("slow").expect("task");
    assert_eq!(task.state, TaskState::Failed);
    assert!(
        task.error
            .as_deref()
            .is_some_and(|err| err.contains("timed out"))
    );
}

#[test]
fn failed_attempt_retries_then_succeeds() {
    let dir = TempDir::new("retry");
    let marker = dir.0.join("retry.marker");
    let worker = script(
        &dir.0,
        "fake-worker",
        &format!(
            "if [ ! -f \"{}\" ]; then touch \"{}\"; echo '{{\"status\":\"failed\",\"summary\":\"first attempt fails\"}}'; exit 1; fi\necho '{{\"status\":\"ok\",\"summary\":\"second attempt works\"}}'",
            marker.display(),
            marker.display()
        ),
    );
    let mut orch = Orchestrator::open(&dir.0);
    let mut cfg = config(&worker);
    cfg.max_retries = 1;
    orch.save_config(cfg).expect("config");
    let mut task = spec("retry-me", &[]);
    task.max_retries = Some(1);
    let run = orch
        .start_with_specs("goal", None, None, vec![task], dir.0.clone())
        .expect("run");
    let done = orch.drive(&run.meta.id, 15, 20, false).expect("drive");
    let task = done.task("retry-me").expect("task");
    assert_eq!(task.state, TaskState::Passed);
    assert_eq!(task.attempts, 2);
    assert_eq!(task.dispatches.len(), 2);
    assert_eq!(
        task.dispatches[0].status,
        lumen_orchestration::DispatchStatus::Failed
    );
    assert_eq!(
        task.dispatches[1].status,
        lumen_orchestration::DispatchStatus::Done
    );
}

#[test]
fn each_task_runs_in_its_own_git_worktree() {
    let probe = std::process::Command::new("git").arg("--version").output();
    assert!(probe.is_ok(), "git must be installed to run this test");
    let dir = TempDir::new("worktree");
    let repo = dir.0.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("README.md"), "hello\n").expect("readme");
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.email", "test@lumen.local"],
        vec!["config", "user.name", "Test"],
        vec!["add", "README.md"],
        vec!["commit", "-q", "-m", "init"],
    ] {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(&args)
            .status()
            .expect("git");
        assert!(status.success(), "git {args:?}");
    }
    let worker = script(
        &dir.0,
        "fake-worker",
        "printf '%s' \"$LUMEN_ORCHESTRATION_TASK_ID\" > \"task-$LUMEN_ORCHESTRATION_TASK_ID.txt\"\necho '{\"status\":\"ok\",\"summary\":\"wrote file\"}'",
    );
    let mut orch = Orchestrator::open(&dir.0);
    let mut cfg = config(&worker);
    cfg.max_concurrent = 2;
    orch.save_config(cfg).expect("config");
    let run = orch
        .start_with_specs(
            "worktrees",
            Some(&repo),
            None,
            vec![spec("one", &[]), spec("two", &[])],
            repo.clone(),
        )
        .expect("run");
    let done = orch.drive(&run.meta.id, 30, 30, false).expect("drive");
    let mut paths = Vec::new();
    for id in ["one", "two"] {
        let task = done.task(id).expect("task");
        assert_eq!(task.state, TaskState::Passed, "{task:?}");
        assert!(!task.worktree.is_empty());
        assert!(
            task.branch.starts_with("lumen-orchestrate-"),
            "{}",
            task.branch
        );
        let worktree = PathBuf::from(&task.worktree);
        assert!(
            worktree.join("README.md").is_file(),
            "{}",
            worktree.display()
        );
        assert!(worktree.join(format!("task-{id}.txt")).is_file());
        assert_ne!(worktree, repo);
        paths.push(worktree);
    }
    assert_ne!(paths[0], paths[1], "tasks share a worktree");
    let _ = Duration::from_secs(0);
}
