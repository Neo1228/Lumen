//! End-to-end runtime tests with fake agent CLIs (POSIX shell scripts on PATH or absolute).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::field_reassign_with_default,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use lumen_common::testutil::{TestDir, sh_wait_until};
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_orchestration::Orchestrator;
use lumen_orchestration::model::{
    AgentConfig, GateSpec, MessageKind, OrchestrationConfig, TaskSpec, TaskState,
};

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    lumen_common::testutil::write_script(&path, &format!("#!/bin/sh\n{body}\n"));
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

/// A repository under `dir`: each task of a run on it gets a folder of its own.
fn committed_repo(dir: &TestDir) -> PathBuf {
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("README.md"), "hello\n").expect("readme");
    lumen_common::testutil::init_repo(&repo);
    for args in [&["add", "README.md"][..], &["commit", "-q", "-m", "init"]] {
        lumen_common::testutil::git(&repo, args);
    }
    repo
}

#[test]
fn dispatches_tasks_in_dependency_order_and_collects_results() {
    let dir = TestDir::new("dispatch");
    let log = dir.join("agent.log");
    let worker = script(
        &dir,
        "fake-worker",
        &format!(
            "echo \"$LUMEN_ORCHESTRATION_TASK_ID|$LUMEN_ORCHESTRATION_ROLE|$LUMEN_ORCHESTRATION_WORKTREE\" >> \"{}\"\necho '{{\"status\":\"ok\",\"summary\":\"finished '\"$LUMEN_ORCHESTRATION_TASK_ID\"'\"}}'",
            log.display()
        ),
    );
    let mut orch = Orchestrator::open(&dir);
    orch.save_config(config(&worker)).expect("save config");
    let workspace = dir.join("workspace");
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
    let run_id = run.meta.id;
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
    let dir = TestDir::new("gate-tests");
    let worker = script(
        &dir,
        "fake-worker",
        "echo '{\"status\":\"ok\",\"summary\":\"ok\"}'",
    );
    let mut orch = Orchestrator::open(&dir);
    let mut cfg = config(&worker);
    cfg.max_retries = 1;
    orch.save_config(cfg).expect("config");
    let mut task = spec("gated", &[]);
    task.gates = vec![GateSpec::Tests {
        command: vec!["false".to_owned()],
    }];
    let run = orch
        .start_with_specs("goal", None, None, vec![task], dir.to_path_buf())
        .expect("run");
    let run_id = run.meta.id;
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
        .start_with_specs("goal", None, None, vec![passing], dir.to_path_buf())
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
fn each_task_runs_in_its_own_git_worktree() {
    let probe = lumen_common::proc::command("git").arg("--version").output();
    assert!(probe.is_ok(), "git must be installed to run this test");
    let dir = TestDir::new("worktree");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("README.md"), "hello\n").expect("readme");
    lumen_common::testutil::init_repo(&repo);
    for args in [&["add", "README.md"][..], &["commit", "-q", "-m", "init"]] {
        lumen_common::testutil::git(&repo, args);
    }
    let worker = script(
        &dir,
        "fake-worker",
        "printf '%s' \"$LUMEN_ORCHESTRATION_TASK_ID\" > \"task-$LUMEN_ORCHESTRATION_TASK_ID.txt\"\necho '{\"status\":\"ok\",\"summary\":\"wrote file\"}'",
    );
    let mut orch = Orchestrator::open(&dir);
    let mut cfg = config(&worker);
    cfg.max_concurrent = 2;
    // The folders are looked at after the run.
    cfg.worker_auto_release = false;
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

    // Ids end in a per-process counter, so the first run of two app launches differs only
    // earlier in the id. Their branches must not collide.
    let mut first = done.clone();
    let mut second = done;
    first.meta.id = "r-18f00000000-100-0".to_owned();
    second.meta.id = "r-18f00000001-101-0".to_owned();
    assert_ne!(first.short_id(), second.short_id());
}

#[test]
fn mail_reaches_a_worker_in_its_prompt_and_after_it_exits() {
    let dir = TestDir::new("mail");
    let log = dir.join("agent.log");
    let gate = dir.join("release");
    let worker = script(
        &dir,
        "fake-worker",
        &format!(
            "printf 'RUN\\n%s\\n' \"$LUMEN_PROMPT\" >> \"{}\"\n{}\necho '{{\"status\":\"ok\",\"summary\":\"ok\"}}'",
            log.display(),
            sh_wait_until(&format!("[ -f \"{}\" ]", gate.display()))
        ),
    );
    let mut orch = Orchestrator::open(&dir);
    orch.save_config(config(&worker)).expect("config");
    let run = orch
        .start_with_specs(
            "goal",
            None,
            None,
            vec![spec("first", &[])],
            dir.to_path_buf(),
        )
        .expect("run");
    let run_id = run.meta.id;
    let send = |orch: &mut Orchestrator, body: &str| {
        orch.send(
            &run_id,
            "coordinator",
            "first",
            MessageKind::Status,
            "note",
            body,
            None,
        )
        .expect("send");
    };
    send(&mut orch, "before-start");
    orch.tick(&run_id).expect("dispatch");
    send(&mut orch, "while-running");
    let refused = orch
        .mark_done(&run_id, "first", true, None)
        .expect_err("unread mail blocks done");
    assert!(refused.to_string().contains("while-running"), "{refused}");
    send(&mut orch, "after-done-attempt");
    std::fs::write(&gate, "").expect("release");
    let done = orch.drive(&run_id, 15, 20, false).expect("drive");
    assert_eq!(done.tasks[0].state, TaskState::Passed);
    let prompts = std::fs::read_to_string(&log).expect("log");
    let runs: Vec<&str> = prompts.split("RUN\n").skip(1).collect();
    assert_eq!(runs.len(), 2, "{prompts}");
    assert!(runs[0].contains("before-start"), "{prompts}");
    assert!(runs[1].contains("after-done-attempt"), "{prompts}");
}

#[test]
fn a_failed_run_still_collects_its_other_agents() {
    let dir = TestDir::new("collect");
    let worker = script(
        &dir,
        "fake-worker",
        "if [ \"$LUMEN_ORCHESTRATION_TASK_ID\" = bad ]; then exit 1; fi\nsleep 1",
    );
    let repo = committed_repo(&dir);
    let mut orch = Orchestrator::open(&dir);
    orch.save_config(config(&worker)).expect("save config");
    let run = orch
        .start_with_specs(
            "ship it",
            Some(&repo),
            None,
            vec![spec("bad", &[]), spec("slow", &[])],
            repo.clone(),
        )
        .expect("run");
    // Both worktrees first, so that both agents start before the one fails.
    orch.tick(&run.meta.id).expect("tick");
    orch.await_worktrees(&run.meta.id);
    let done = orch.drive(&run.meta.id, 15, 20, false).expect("drive");
    let slow = done.task("slow").expect("slow");
    assert_eq!(slow.state, TaskState::Passed, "{slow:?}");
}
