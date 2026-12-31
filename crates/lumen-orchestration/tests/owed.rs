//! What a run owes after a lost process, a failed step or a cut-off gate.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use lumen_common::proc::{login_env, machine_id};
use lumen_common::testutil::{TestDir, sh_wait_until};
use lumen_orchestration::graph;
use lumen_orchestration::model::{
    AgentConfig, AgentKind, Dispatch, DispatchStatus, Event, Failure, GateSpec,
    OrchestrationConfig, Run, TaskSpec, TaskState,
};
use lumen_orchestration::{Orchestrator, Store};
use lumen_workspace::folder_review;

const DATA: &str = "LUMEN_OWED_DATA";
const RUN: &str = "LUMEN_OWED_RUN";
const OK: &str = "echo '{\"status\":\"ok\",\"summary\":\"ok\"}'";

struct Fixture {
    /// Removed with the fixture.
    _dir: TestDir,
    data: PathBuf,
    work: PathBuf,
    run: String,
}

impl Drop for Fixture {
    /// End the agents and gates the run still has, also when the test failed.
    fn drop(&mut self) {
        let _ = Orchestrator::open(&self.data).cancel(&self.run, None);
    }
}

fn shell(script: &str) -> AgentConfig {
    AgentConfig {
        program: "sh".to_owned(),
        args: vec!["-c".to_owned(), script.to_owned()],
    }
}

fn config(worker: &str, reviewer: &str) -> OrchestrationConfig {
    OrchestrationConfig {
        worker_agent: shell(worker),
        reviewer_agent: shell(reviewer),
        max_retries: 1,
        timeout_secs: 60,
        worker_auto_release: false,
        ..OrchestrationConfig::default()
    }
}

fn spec(id: &str, gates: Vec<GateSpec>) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: id.to_owned(),
        prompt: id.to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates,
        max_retries: None,
        timeout_secs: None,
    }
}

fn tests_gate(script: &str) -> GateSpec {
    GateSpec::Tests {
        command: ["sh", "-c", script].map(str::to_owned).to_vec(),
    }
}

impl Fixture {
    fn new(tag: &str, config: OrchestrationConfig, tasks: Vec<TaskSpec>) -> Self {
        let dir = TestDir::new(tag);
        let data = dir.join("data");
        let work = dir.join("work");
        std::fs::create_dir_all(&work).expect("workspace");
        let mut orch = Orchestrator::open(&data);
        orch.save_config(config).expect("config");
        let run = orch
            .start_with_specs("goal", None, None, tasks, work.clone())
            .expect("run")
            .meta
            .id;
        Self {
            _dir: dir,
            data,
            work,
            run,
        }
    }

    fn engine(&self) -> Orchestrator {
        Orchestrator::open(&self.data)
    }

    fn load(&self) -> Run {
        Store::new(&self.data).load_run(&self.run).expect("run")
    }

    fn drive(&self) -> Run {
        self.engine()
            .drive(&self.run, 60, 20, false)
            .expect("drive")
    }

    fn lines(&self, file: &str) -> usize {
        std::fs::read_to_string(self.work.join(file))
            .unwrap_or_default()
            .lines()
            .count()
    }

    /// Record a running dispatch a driver that is gone would have left.
    fn leave_behind(&self, dispatch: Dispatch) {
        let store = Store::new(&self.data);
        store
            .with_lock(|store| {
                let run = store.load_run(&self.run)?;
                let mut task = run.tasks[0].clone();
                task.state = TaskState::Running;
                task.attempts += 1;
                task.dispatches.push(Dispatch {
                    task_id: task.id.clone(),
                    status: DispatchStatus::Running,
                    host: machine_id().to_owned(),
                    ..dispatch
                });
                store.append_event(&self.run, &Event::TaskUpdated { task })
            })
            .expect("record");
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Not a test of its own: a driver in a process that can be killed.
#[test]
fn a_driver_to_be_killed() {
    let (Ok(data), Ok(run)) = (login_env::var(DATA), login_env::var(RUN)) else {
        return;
    };
    let mut orch = Orchestrator::open(Path::new(&data));
    orch.drive(&run, 60, 20, false).expect("drive");
}

#[test]
fn a_cut_off_gate_asks_the_person_and_resume_keeps_the_work() {
    // The gate hangs the first time only.
    let gate = "echo ran >> gates; [ -f again ] || { touch again; sleep 600; }";
    let fixture = Fixture::new(
        "cut-off",
        config(&format!("echo ran >> workers; {OK}"), OK),
        vec![spec("a", vec![tests_gate(gate)])],
    );
    let mut driver = lumen_common::proc::command(std::env::current_exe().expect("test binary"))
        .args(["a_driver_to_be_killed", "--exact"])
        .env(DATA, &fixture.data)
        .env(RUN, &fixture.run)
        .stdout(Stdio::null())
        .spawn()
        .expect("driver");
    wait_for("the gate", || {
        fixture.lines("gates") == 1
            && fixture.load().tasks[0]
                .gate_run
                .as_ref()
                .is_some_and(|gate| gate.pid > 1)
    });
    driver.kill().expect("kill");
    driver.wait().expect("reap");

    let mut orch = fixture.engine();
    wait_for("the question", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.load().tasks[0].blocked.is_some()
    });
    orch.tick(&fixture.run).expect("tick");
    assert_eq!(fixture.lines("gates"), 1, "no gate runs again by itself");
    drop(orch);

    let mut orch = fixture.engine();
    assert_eq!(orch.recover(&fixture.run).expect("resume"), ["a"]);
    let run = orch.drive(&fixture.run, 60, 20, false).expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    assert_eq!(
        (fixture.lines("gates"), fixture.lines("workers")),
        (2, 1),
        "the gate ran again, the worker did not"
    );
}

#[test]
fn a_gate_runs_beside_the_driver_and_a_late_result_is_dropped() {
    let fixture = Fixture::new(
        "gate-thread",
        config(OK, OK),
        vec![spec(
            "a",
            vec![tests_gate(&sh_wait_until("[ -f release ]"))],
        )],
    );
    let mut orch = fixture.engine();
    wait_for("the gate", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.load().tasks[0].gate_run.is_some()
    });
    // The driver keeps stepping while the command runs.
    let before = Instant::now();
    orch.tick(&fixture.run).expect("tick");
    assert!(before.elapsed() < Duration::from_secs(10));
    // A person rejects the gate meanwhile: its result no longer counts.
    fixture
        .engine()
        .record_gate(&fixture.run, "a", false, Some("no"))
        .expect("reject");
    std::fs::write(fixture.work.join("release"), "").expect("release");
    let run = orch.drive(&fixture.run, 60, 20, false).expect("drive");
    let task = &run.tasks[0];
    assert_eq!(
        task.state,
        TaskState::Passed,
        "the second attempt's own gate"
    );
    assert_eq!(task.attempts, 2);
}

#[test]
fn a_failed_tests_gate_runs_once_more_and_a_pass_marks_the_task_flaky() {
    let fixture = Fixture::new(
        "flaky",
        config(OK, OK),
        vec![spec(
            "a",
            vec![tests_gate(
                "echo ran >> gates; [ -f again ] || { touch again; echo broke; exit 1; }",
            )],
        )],
    );
    let task = &fixture.drive().tasks[0];
    assert_eq!(
        (task.state, task.flaky, task.attempts),
        (TaskState::Passed, true, 1)
    );
    let output = task.gate_output.as_deref().unwrap_or_default();
    assert!(
        output.contains("broke") && output.contains("first run"),
        "{output}"
    );
    assert_eq!(fixture.lines("gates"), 2);
}

#[test]
fn feedback_keeps_the_head_and_the_tail_of_a_long_log() {
    // The markers are computed, so that the command line shown does not hold them.
    let gate = "echo MARK-$((100+1)); i=0; while [ $i -lt 2000 ]; do echo \"line $i of the log\"; \
                i=$((i+1)); done; echo MARK-$((200+2)); exit 3";
    let fixture = Fixture::new(
        "feedback",
        config(
            &format!("printf '%s' \"$LUMEN_PROMPT\" >> prompts; {OK}"),
            OK,
        ),
        vec![spec("a", vec![tests_gate(gate)])],
    );
    let task = &fixture.drive().tasks[0];
    assert_eq!((task.state, task.attempts), (TaskState::Failed, 2));
    let feedback = task.feedback.as_deref().expect("feedback");
    for part in ["tests gate failed", "exit 3", "MARK-101", "MARK-202"] {
        assert!(feedback.contains(part), "{part}: {feedback}");
    }
    assert!(feedback.chars().count() < 9_000);
    let prompts = std::fs::read_to_string(fixture.work.join("prompts")).expect("prompts");
    assert!(prompts.contains("The previous attempt failed") && prompts.contains("MARK-202"));
}

#[test]
fn a_reviewer_without_a_decision_is_asked_again_without_a_worker_attempt() {
    let reviewer = "echo ran >> reviews; [ -f again ] || { touch again; echo lost; exit 0; }; \
                    echo '{\"approved\":true}'";
    let fixture = Fixture::new(
        "no-decision",
        config(&format!("echo ran >> workers; {OK}"), reviewer),
        vec![spec("a", vec![GateSpec::default_review()])],
    );
    let mut orch = fixture.engine();
    wait_for("the failure", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.load().tasks[0].infra_failures == 1
    });
    let task = &fixture.load().tasks[0];
    assert_eq!((task.state, task.attempts), (TaskState::Review, 1));
    assert!(task.not_before.is_some());
    let run = orch.drive(&fixture.run, 60, 20, false).expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    assert_eq!((fixture.lines("reviews"), fixture.lines("workers")), (2, 1));
}

#[test]
fn an_agent_that_cannot_start_costs_no_attempt_and_waits() {
    let mut settings = config(OK, OK);
    settings.worker_agent = AgentConfig {
        program: "lumen-no-such-program".to_owned(),
        args: Vec::new(),
    };
    let fixture = Fixture::new("no-program", settings, vec![spec("a", Vec::new())]);
    let mut orch = fixture.engine();
    wait_for("the failure", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.load().tasks[0].infra_failures == 1
    });
    orch.tick(&fixture.run).expect("tick");
    let task = &fixture.load().tasks[0];
    assert_eq!(
        (task.state, task.attempts, task.dispatches.len()),
        (TaskState::Ready, 0, 1),
        "not tried again before its time"
    );
}

#[test]
fn failure_classes_count_differently() {
    let fixture = Fixture::new("classes", config(OK, OK), vec![spec("a", Vec::new())]);
    let mut run = fixture.load();
    for failures in 1..=graph::MAX_INFRA_FAILURES {
        graph::fail_task(&mut run, "a", &Failure::Infrastructure, "spawn", 1_000);
        let task = run.task("a").expect("task");
        assert_eq!((task.state, task.attempts), (TaskState::Ready, 0));
        if failures < graph::MAX_INFRA_FAILURES {
            let wait = graph::retry_delay_secs(failures);
            assert_eq!(task.not_before, Some(1_000 + wait));
            assert!(!graph::may_start(&run, task, 1_000));
            assert!(graph::may_start(&run, task, 1_000 + wait));
            // A clock set far back holds nothing.
            assert!(graph::may_start(&run, task, 1));
        }
    }
    let task = run.task("a").expect("task");
    assert!(
        task.blocked
            .as_ref()
            .is_some_and(|held| held.until.is_none())
    );
    assert!(!graph::may_start(&run, task, u64::MAX));
    assert_eq!(
        [1, 2, 3, 7, 40].map(graph::retry_delay_secs),
        [5, 10, 20, 300, 300]
    );
    graph::retry_task(&mut run, "a").expect("a person lifts it");
    let task = run.task("a").expect("task");
    assert!(task.blocked.is_none() && task.infra_failures == 0);
    let limit = Failure::Blocked {
        until: Some(5_000),
        program_wide: true,
    };
    graph::fail_task(&mut run, "a", &limit, "usage limit", 1_000);
    let task = run.task("a").expect("task");
    assert!(!graph::may_start(&run, task, 4_999));
    assert!(graph::may_start(&run, task, 5_000));
    assert_eq!((task.attempts, task.infra_failures), (0, 0));
}

#[test]
fn a_lost_process_is_requeued_and_the_third_one_fails_the_task() {
    let fixture = Fixture::new("lost", config("sleep 600", OK), vec![spec("a", Vec::new())]);
    // A provider's dispatch has no pid: it ended with the driver that had it.
    fixture.leave_behind(Dispatch {
        id: "d-lost".to_owned(),
        in_process: true,
        ..Dispatch::default()
    });
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    let task = &fixture.load().tasks[0];
    assert_eq!((task.interruptions, task.attempts), (1, 1));
    assert_eq!(task.dispatches[0].status, DispatchStatus::Interrupted);
    assert_eq!(task.dispatches.len(), 2, "dispatched again");
    orch.cancel(&fixture.run, None).expect("cancel");
    orch.settle(&fixture.run).expect("settle");

    orch.retry(&fixture.run, "a").expect("retry");
    let mut run = fixture.load();
    for lost in 1..=graph::MAX_INTERRUPTIONS {
        run.tasks[0].state = TaskState::Running;
        graph::interrupt_task(&mut run, "a", 7);
        assert_eq!(run.tasks[0].interruptions, lost);
    }
    assert_eq!(run.tasks[0].state, TaskState::Failed);
}

#[test]
fn a_command_dispatch_whose_process_is_gone_goes_back_to_work() {
    let fixture = Fixture::new("gone", config(OK, OK), vec![spec("a", Vec::new())]);
    let mut command = lumen_common::proc::command("true");
    let mut ended = lumen_common::proc::spawn_group(&mut command).expect("spawn");
    ended.wait().expect("reap");
    fixture.leave_behind(Dispatch {
        id: "d-gone".to_owned(),
        pid: Some(ended.id()),
        ..Dispatch::default()
    });
    let task = &fixture.drive().tasks[0];
    assert_eq!(
        (task.state, task.interruptions, task.attempts),
        (TaskState::Passed, 1, 1)
    );
}

#[test]
fn creating_and_removing_a_worktree_runs_no_hook() {
    let dir = TestDir::new("hooks");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("README.md"), "hello\n").expect("readme");
    lumen_common::testutil::init_repo(&repo);
    for args in [&["add", "README.md"][..], &["commit", "-q", "-m", "init"]] {
        lumen_common::testutil::git(&repo, args);
    }
    let ran = dir.join("hook-ran");
    for name in ["post-checkout", "reference-transaction"] {
        lumen_common::testutil::write_script(
            &repo.join(".git/hooks").join(name),
            &format!("#!/bin/sh\ntouch '{}'\n", ran.display()),
        );
    }
    let data = dir.join("data");
    let seen = folder_review::review(&data, &repo);
    folder_review::record(&data, &repo, &seen).expect("review");
    let mut orch = Orchestrator::open(&data);
    let mut settings = config(OK, OK);
    settings.worker_auto_release = true;
    settings.worker_kind = AgentKind::Command;
    orch.save_config(settings).expect("config");
    let run = orch
        .start_with_specs(
            "goal",
            Some(&repo),
            None,
            vec![spec("a", Vec::new())],
            repo.clone(),
        )
        .expect("run");
    let done = orch.drive(&run.meta.id, 60, 20, false).expect("drive");
    assert_eq!(done.tasks[0].state, TaskState::Passed);
    assert!(!Path::new(&done.tasks[0].worktree).exists(), "released");
    assert!(!ran.exists(), "a repository hook ran");
    // A worktree the user makes is theirs, hooks and all.
    let spec = lumen_workspace::worktree_scan::CreateSpec {
        name: "mine".to_owned(),
        branch: "mine".to_owned(),
        base: String::new(),
        fetch: false,
        sparse: Vec::new(),
        include_globs: Vec::new(),
        placement: lumen_workspace::placement::Placement::default(),
        home: None,
    };
    lumen_workspace::worktree_scan::create(&repo, &spec).expect("worktree");
    assert!(ran.exists(), "the user's hook did not run");
}
