//! One driver per run and one live process per task, with real processes: drivers are killed at
//! every step of the dispatch order.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]
#![cfg(unix)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use lumen_common::proc::{GroupState, group_state, login_env, machine_id};
use lumen_common::testutil::{TestDir, sh_wait_until};
use lumen_orchestration::model::{
    AgentConfig, Dispatch, DispatchStatus, Event, GateSpec, OrchestrationConfig, Run, TaskSpec,
    TaskState, task_name,
};
use lumen_orchestration::{DispatchStep, OrchestrationError, Orchestrator, Store};
use lumen_workspace::folder_review;

const DATA: &str = "LUMEN_OWNERSHIP_DATA";
const RUN: &str = "LUMEN_OWNERSHIP_RUN";
const STOP_AT: &str = "LUMEN_OWNERSHIP_STOP_AT";
const STEPS: [DispatchStep; 4] = [
    DispatchStep::Recorded,
    DispatchStep::Spawned,
    DispatchStep::PidRecorded,
    DispatchStep::HandedOver,
];

struct Fixture {
    dir: TestDir,
    data: PathBuf,
    run: String,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Nothing of a test outlives it.
        for pid in self.started() {
            let _ = lumen_common::proc::command("kill")
                .args(["-KILL", "--", &format!("-{pid}")])
                .stderr(Stdio::null())
                .status();
        }
    }
}

impl Fixture {
    /// A run of `tasks` whose worker notes its task and process group, then does `body`.
    fn new(tag: &str, tasks: Vec<TaskSpec>, body: &str) -> Self {
        let dir = TestDir::new(tag);
        let data = dir.join("data");
        let workspace = dir.join("work");
        std::fs::create_dir_all(&workspace).expect("workspace");
        // With several tasks at once each needs a folder of its own, so a repository.
        let shared = tasks.len() > 1;
        if shared {
            std::fs::write(workspace.join("README.md"), "hello\n").expect("readme");
            lumen_common::testutil::init_repo(&workspace);
            for args in [&["add", "README.md"][..], &["commit", "-q", "-m", "init"]] {
                lumen_common::testutil::git(&workspace, args);
            }
        }
        let worker = dir.join("fake-worker");
        lumen_common::testutil::write_script(
            &worker,
            &format!(
                "#!/bin/sh\necho \"$LUMEN_ORCHESTRATION_TASK_ID $$\" >> \"{log}\"\n{body}\n",
                log = dir.join("started").display()
            ),
        );
        let mut orch = Orchestrator::open(&data);
        orch.save_config(OrchestrationConfig {
            worker_agent: AgentConfig {
                program: worker.to_string_lossy().into_owned(),
                args: Vec::new(),
            },
            reviewer_agent: AgentConfig {
                program: "sh".to_owned(),
                args: vec![
                    "-c".to_owned(),
                    "echo '{\"approved\":true,\"summary\":\"read\"}'".to_owned(),
                ],
            },
            max_concurrent: 4,
            max_retries: 1,
            timeout_secs: 60,
            worker_auto_release: false,
            ..OrchestrationConfig::default()
        })
        .expect("config");
        let repo = shared.then(|| workspace.clone());
        let run = orch
            .start_with_specs("goal", repo.as_deref(), None, tasks, workspace)
            .expect("run")
            .meta
            .id;
        Self { dir, data, run }
    }

    fn lines(&self) -> Vec<(String, u32)> {
        std::fs::read_to_string(self.dir.join("started"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (task, pid) = line.split_once(' ')?;
                Some((task.to_owned(), pid.parse().ok()?))
            })
            .collect()
    }

    fn started(&self) -> Vec<u32> {
        self.lines().into_iter().map(|(_, pid)| pid).collect()
    }

    fn release(&self) {
        std::fs::write(self.dir.join("release"), "").expect("release");
    }

    fn engine(&self) -> Orchestrator {
        Orchestrator::open(&self.data)
    }

    fn load(&self) -> Run {
        Store::new(&self.data).load_run(&self.run).expect("run")
    }

    /// Another process that drives the run, stopping for good at `stop_at`.
    fn driver(&self, stop_at: Option<DispatchStep>) -> Child {
        let mut command =
            lumen_common::proc::command(std::env::current_exe().expect("test binary"));
        command
            .args(["a_driver_in_a_process_of_its_own", "--exact", "--nocapture"])
            .env(DATA, &self.data)
            .env(RUN, &self.run)
            .stdout(Stdio::null());
        if let Some(step) = stop_at {
            command.env(STOP_AT, format!("{step:?}"));
        }
        command.spawn().expect("driver")
    }

    /// Kill a driver once it stands at `step`.
    fn kill_driver_at(&self, step: DispatchStep) {
        let mut child = self.driver(Some(step));
        wait_for("the step", || self.data.join("stopped").exists());
        if step != DispatchStep::Recorded {
            wait_for("the agent", || !self.lines().is_empty());
        }
        child.kill().expect("kill");
        child.wait().expect("reap");
    }
}

/// Not a test of its own: the body of [`Fixture::driver`].
#[test]
fn a_driver_in_a_process_of_its_own() {
    let (Ok(data), Ok(run)) = (login_env::var(DATA), login_env::var(RUN)) else {
        return;
    };
    let data = PathBuf::from(data);
    let mut orch = Orchestrator::open(&data);
    if let Ok(stop_at) = login_env::var(STOP_AT) {
        let marker = data.join("stopped");
        orch = orch.with_step_hook(move |step| {
            if format!("{step:?}") == stop_at {
                std::fs::write(&marker, "").expect("marker");
                loop {
                    std::thread::park();
                }
            }
        });
    }
    orch.drive(&run, 60, 20, false).expect("drive");
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn gone(pid: u32) -> bool {
    group_state(pid, None) == GroupState::Gone
}

fn spec(id: &str) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: id.to_owned(),
        prompt: id.to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    }
}

/// Waits to be released, then reports success.
fn waits(dir_marker: &str) -> String {
    let released = format!("[ -f \"$(dirname \"$0\")/{dir_marker}\" ]");
    format!(
        "{}\necho '{{\"status\":\"ok\",\"summary\":\"ok\"}}'",
        sh_wait_until(&released)
    )
}

#[test]
fn a_second_engine_starts_nothing_and_recover_changes_nothing_while_one_drives() {
    let fixture = Fixture::new("two-engines", vec![spec("a"), spec("b")], &waits("release"));
    let (mut first, mut second) = (fixture.engine(), fixture.engine());
    // The first tick has the worktrees made, off the driver.
    first.tick(&fixture.run).expect("tick");
    first.await_worktrees(&fixture.run);
    assert_eq!(
        first.tick(&fixture.run).expect("tick").dispatched,
        ["a", "b"]
    );
    wait_for("both agents", || fixture.lines().len() == 2);
    let path = Store::new(&fixture.data)
        .events_path(&fixture.run)
        .expect("path");
    let log = std::fs::read(&path).expect("log");
    assert!(
        second
            .tick(&fixture.run)
            .expect("tick")
            .dispatched
            .is_empty()
    );
    assert!(second.recover(&fixture.run).expect("live").is_empty());
    assert!(first.recover(&fixture.run).expect("its own").is_empty());
    assert_eq!(std::fs::read(&path).expect("log"), log);
    fixture.release();
    let run = first.drive(&fixture.run, 60, 20, false).expect("drive");
    assert!(run.tasks.iter().all(|task| task.state == TaskState::Passed));
    assert_eq!(fixture.lines().len(), 2);
}

#[test]
fn two_processes_on_one_run_start_each_task_once() {
    let tasks = vec![spec("a"), spec("b"), spec("c")];
    let fixture = Fixture::new("two-processes", tasks, &waits("release"));
    let mut drivers = [fixture.driver(None), fixture.driver(None)];
    wait_for("the agents", || fixture.lines().len() >= 3);
    std::thread::sleep(Duration::from_millis(300));
    fixture.release();
    for driver in &mut drivers {
        assert!(driver.wait().expect("driver").success());
    }
    let mut started: Vec<String> = fixture.lines().into_iter().map(|(task, _)| task).collect();
    started.sort();
    assert_eq!(started, ["a", "b", "c"]);
}

#[test]
fn a_driver_killed_at_any_step_leaves_no_second_agent() {
    for step in STEPS {
        let fixture = Fixture::new("killed", vec![spec("a")], "sleep 600");
        fixture.kill_driver_at(step);
        let first = fixture.started();
        let recorded = fixture.load().tasks[0].dispatches[0].pid;
        let handled = matches!(step, DispatchStep::PidRecorded | DispatchStep::HandedOver);
        assert_eq!(recorded.is_some(), handled, "{step:?}");

        // A new driver restarts nothing by itself.
        let mut orch = fixture.engine();
        orch.tick(&fixture.run).expect("tick");
        assert_eq!(
            fixture.load().tasks[0].state,
            TaskState::Running,
            "{step:?}"
        );
        assert_eq!(fixture.load().tasks[0].dispatches.len(), 1, "{step:?}");

        // A person confirms; what the dead driver recorded is ended first.
        assert_eq!(orch.recover(&fixture.run).expect("recover"), ["a"]);
        if handled {
            assert!(gone(first[0]), "{step:?}");
        }
        orch.tick(&fixture.run).expect("tick");
        wait_for("the second agent", || {
            fixture.lines().len() == first.len() + 1
        });
        orch.cancel(&fixture.run, None).expect("cancel");
        orch.settle(&fixture.run).expect("settle");
    }
}

#[test]
fn a_cancel_with_no_driver_ends_what_the_dead_one_left() {
    let fixture = Fixture::new("orphan", vec![spec("a")], "sleep 600");
    fixture.kill_driver_at(DispatchStep::HandedOver);
    let pid = fixture.started()[0];
    assert!(!gone(pid));
    fixture
        .engine()
        .cancel(&fixture.run, Some("a"))
        .expect("cancel");
    assert!(gone(pid));
}

#[test]
fn a_reported_agent_is_ended_after_its_grace_and_its_late_reports_are_refused() {
    let fixture = Fixture::new("late-done", vec![spec("a")], "sleep 600");
    let mut orch = fixture.engine().with_done_grace(Duration::from_millis(100));
    orch.tick(&fixture.run).expect("tick");
    wait_for("the agent", || fixture.lines().len() == 1);
    let first = fixture.load().tasks[0].dispatches[0].id.clone();
    let mut other = fixture.engine();
    other
        .record_done_from(&fixture.run, "a", Some(&first), false, Some("broke"))
        .expect("report");
    // The task is ready again, and stays undispatched while the old agent runs.
    assert!(orch.tick(&fixture.run).expect("tick").dispatched.is_empty());
    wait_for("the second agent", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.lines().len() == 2
    });
    assert!(gone(fixture.started()[0]), "one live process per task");
    let late = other.record_done_from(&fixture.run, "a", Some(&first), true, None);
    assert!(late.is_err(), "{late:?}");
    assert_eq!(fixture.load().tasks[0].state, TaskState::Running);
    orch.cancel(&fixture.run, None).expect("cancel");
    orch.settle(&fixture.run).expect("settle");
}

#[test]
fn a_retry_does_not_let_off_the_process_of_the_cancelled_dispatch() {
    let fixture = Fixture::new("retry-mark", vec![spec("a")], "sleep 600");
    let mut orch = fixture.engine();
    orch.tick(&fixture.run).expect("tick");
    wait_for("the agent", || fixture.lines().len() == 1);
    let mut other = fixture.engine();
    other.cancel(&fixture.run, Some("a")).expect("cancel");
    other.retry(&fixture.run, "a").expect("retry");
    wait_for("the second agent", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.lines().len() == 2
    });
    assert!(gone(fixture.started()[0]));
    assert_eq!(
        fixture.load().tasks[0].dispatches[0].status,
        DispatchStatus::Cancelled
    );
    orch.cancel(&fixture.run, None).expect("cancel");
    orch.settle(&fixture.run).expect("settle");
}

#[test]
fn a_task_added_as_the_driver_leaves_still_runs() {
    let fixture = Fixture::new("leaving", vec![spec("a")], &waits("release"));
    fixture.release();
    let mut orch = fixture.engine();
    wait_for("the end", || {
        orch.tick(&fixture.run).expect("tick").run.tasks[0].state == TaskState::Passed
            && orch.idle(&fixture.run)
    });
    let store = Store::new(&fixture.data);
    assert!(store.driver_held(&fixture.run));
    fixture
        .engine()
        .add_task(&fixture.run, spec("b"))
        .expect("add");
    assert!(!orch.leave(&fixture.run).expect("look"), "work is owed");
    let run = orch.drive(&fixture.run, 60, 20, false).expect("drive");
    assert!(run.tasks.iter().all(|task| task.state == TaskState::Passed));
    assert!(
        !store.driver_held(&fixture.run),
        "a finished run has no driver"
    );
}

#[test]
fn a_report_recorded_beside_a_driver_leaves_the_gate_to_it() {
    let mut task = spec("a");
    task.gates = vec![GateSpec::Tests {
        command: ["sh", "-c", "echo ran >> ../gate"]
            .map(str::to_owned)
            .to_vec(),
    }];
    let fixture = Fixture::new("owed-gate", vec![task], "sleep 600");
    let mut orch = fixture.engine().with_done_grace(Duration::from_millis(100));
    orch.tick(&fixture.run).expect("tick");
    wait_for("the agent", || fixture.lines().len() == 1);
    let run = fixture
        .engine()
        .mark_done(&fixture.run, "a", true, None)
        .expect("report");
    assert_eq!(run.tasks[0].state, TaskState::Verifying);
    assert!(!fixture.dir.join("gate").exists());
    let run = orch.drive(&fixture.run, 60, 20, false).expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
    assert_eq!(run.tasks[0].gate_run, None);
    assert!(
        gone(fixture.started()[0]),
        "the gate ran after the agent left"
    );
    let ran = std::fs::read_to_string(fixture.dir.join("gate")).expect("gate");
    assert_eq!(ran, "ran\n");
}

#[test]
fn the_server_applies_what_a_report_started() {
    let mut task = spec("a");
    task.gates = vec![GateSpec::default_review()];
    let fixture = Fixture::new("serve", vec![task], "exit 0");
    let server = lumen_orchestration::start_server(&fixture.data, "127.0.0.1", 0).expect("server");
    let endpoint = Store::new(&fixture.data)
        .read_api_endpoint()
        .expect("endpoint");
    let address = endpoint.url.trim_start_matches("http://").to_owned();
    let body = r#"{"task":"a","status":"ok"}"#;
    let mut stream = std::net::TcpStream::connect(&address).expect("connect");
    write!(
        stream,
        "POST /runs/{}/done HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{body}",
        fixture.run,
        endpoint.token,
        body.len()
    )
    .expect("request");
    let mut reply = String::new();
    stream.read_to_string(&mut reply).expect("reply");
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    wait_for("the review", || {
        fixture.load().tasks[0].state == TaskState::Passed
    });
    wait_for("the release", || {
        !Store::new(&fixture.data).driver_held(&fixture.run)
    });
    drop(server);
}

#[test]
fn a_process_that_cannot_be_told_apart_blocks_recover_retry_and_dispatch() {
    let fixture = Fixture::new("unknown", vec![spec("a")], "exit 0");
    let mut command = lumen_common::proc::command("sleep");
    command.arg("600");
    let mut other = lumen_common::proc::spawn_group(&mut command).expect("spawn");
    let store = Store::new(&fixture.data);
    let run_id = fixture.run.clone();
    store
        .with_lock(|store| {
            let mut run = store.load_run(&run_id)?;
            let task = run.task_mut("a").ok_or("task".to_owned())?;
            task.state = TaskState::Running;
            task.attempts = 1;
            // A record without a start time: the group with this number may be anyone's.
            task.dispatches = vec![Dispatch {
                id: "d-old".to_owned(),
                task_id: "a".to_owned(),
                status: DispatchStatus::Running,
                pid: Some(other.id()),
                host: machine_id().to_owned(),
                ..Dispatch::default()
            }];
            let task = task.clone();
            store.append_event(&run_id, &Event::TaskUpdated { task })
        })
        .expect("record");
    let mut orch = fixture.engine();
    assert!(orch.recover(&fixture.run).expect("recover").is_empty());
    assert_eq!(fixture.load().tasks[0].state, TaskState::Running);
    orch.cancel(&fixture.run, Some("a")).expect("cancel");
    orch.retry(&fixture.run, "a").expect("retry");
    assert!(orch.tick(&fixture.run).expect("tick").dispatched.is_empty());
    let held = fixture.load().tasks[0].blocked.clone().expect("held");
    assert!(held.reason.contains("may still run"), "{}", held.reason);
    assert!(matches!(other.try_wait(), Ok(None)), "and it is left alone");
    other.kill().expect("kill");
    other.wait().expect("reap");
    assert_eq!(orch.tick(&fixture.run).expect("tick").dispatched, ["a"]);
    orch.settle(&fixture.run).expect("settle");
}

#[test]
fn nothing_starts_or_resumes_in_a_folder_with_an_open_review() {
    let fixture = Fixture::new("untrusted", vec![spec("a")], "exit 0");
    let workspace = fixture.dir.join("work");
    std::fs::write(workspace.join(".mcp.json"), "{\"mcpServers\":{}}").expect("servers");
    let mut orch = fixture.engine();
    let refused = [
        orch.tick(&fixture.run).map(drop),
        orch.recover(&fixture.run).map(drop),
        orch.start_with_specs("goal", None, None, vec![spec("b")], workspace.clone())
            .map(drop),
        orch.start("goal", Some(&workspace), None, None, 0)
            .map(drop),
    ];
    for result in refused {
        assert!(
            matches!(result, Err(OrchestrationError::Untrusted(_))),
            "{result:?}"
        );
    }
    assert!(fixture.lines().is_empty());
    let seen = folder_review::review(&fixture.data, &workspace);
    folder_review::record(&fixture.data, &workspace, &seen).expect("accept");
    assert_eq!(orch.tick(&fixture.run).expect("tick").dispatched, ["a"]);
    orch.settle(&fixture.run).expect("settle");
}

#[test]
fn a_hook_a_worker_plants_stops_the_reviewer() {
    let mut task = spec("a");
    task.gates = vec![GateSpec::default_review()];
    let fixture = Fixture::new(
        "planted",
        vec![task],
        "echo '{}' > .mcp.json\necho '{\"status\":\"ok\",\"summary\":\"ok\"}'",
    );
    let mut orch = fixture.engine();
    wait_for("the hold", || {
        orch.tick(&fixture.run).expect("tick");
        fixture.load().tasks[0].blocked.is_some()
    });
    let held = &fixture.load().tasks[0];
    assert_eq!((held.state, held.dispatches.len()), (TaskState::Review, 1));
    // A person reviews the folder; the run goes on by itself.
    let folder = fixture.dir.join("work");
    let seen = folder_review::review(&fixture.data, &folder);
    folder_review::record(&fixture.data, &folder, &seen).expect("accept");
    let run = orch.drive(&fixture.run, 60, 20, false).expect("drive");
    assert_eq!(run.tasks[0].state, TaskState::Passed);
}

#[test]
fn ids_that_clean_to_one_name_get_their_own_branches() {
    let ids = ["api_v1", "api.v1", "API_v1"];
    let names: std::collections::HashSet<String> = ids
        .iter()
        .map(|id| task_name(id).to_ascii_lowercase())
        .collect();
    assert_eq!(names.len(), 3, "also where names ignore case: {names:?}");
    let dir = TestDir::new("names");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("README.md"), "hello\n").expect("readme");
    lumen_common::testutil::init_repo(&repo);
    for args in [&["add", "README.md"][..], &["commit", "-q", "-m", "init"]] {
        lumen_common::testutil::git(&repo, args);
    }
    let mut orch = Orchestrator::open(&dir.join("data"));
    orch.save_config(OrchestrationConfig {
        worker_agent: AgentConfig {
            program: "true".to_owned(),
            args: Vec::new(),
        },
        max_concurrent: 3,
        worker_auto_release: false,
        ..OrchestrationConfig::default()
    })
    .expect("config");
    let run = orch
        .start_with_specs(
            "goal",
            Some(&repo),
            None,
            ids.map(spec).to_vec(),
            repo.clone(),
        )
        .expect("run");
    let done = orch.drive(&run.meta.id, 60, 20, false).expect("drive");
    let mut branches = std::collections::HashSet::new();
    let mut folders = std::collections::HashSet::new();
    for task in &done.tasks {
        assert_eq!(task.state, TaskState::Passed, "{task:?}");
        branches.insert(task.branch.to_ascii_lowercase());
        folders.insert(
            Path::new(&task.worktree)
                .to_string_lossy()
                .to_ascii_lowercase(),
        );
    }
    assert_eq!(
        (branches.len(), folders.len()),
        (3, 3),
        "{branches:?} {folders:?}"
    );
}
