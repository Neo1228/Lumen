//! Orchestration state tests: settings edits persist to `config.json`, the dashboard reads the
//! JSONL store, recovery requeues interrupted tasks and the page opens from the palette keyword.

use super::support::*;
use crate::*;
#[cfg(unix)]
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

#[test]
fn settings_edit_and_persist_orchestration_config() {
    let (mut state, _dir) = fresh_state("orch-settings");
    let defaults = state.orchestration_config();
    assert_eq!(defaults.max_concurrent, 3);
    state.settings_select_pane(SettingsPane::Agent);
    assert_eq!(state.settings_ui().pane(), SettingsPane::Agent);
    state.orchestration_step(OrchestrationNumber::Concurrency, 2);
    state.orchestration_step(OrchestrationNumber::Retries, 1);
    state.orchestration_step(OrchestrationNumber::Depth, -2);
    state.orchestration_step(OrchestrationNumber::Timeout, 1);
    state.orchestration_cycle_agent(OrchestrationRole::Worker, 1);
    state.orchestration_set_tests_gate(true);
    state.orchestration_set_review_gate(true);
    state.orchestration_set_prompt("Plan tightly and verify every change.");
    let config = state.orchestration_config();
    assert_eq!(config.max_concurrent, 5);
    assert_eq!(config.max_retries, 2);
    assert_eq!(config.max_worker_depth, 2);
    assert_eq!(config.timeout_secs, 2_100);
    assert_eq!(config.worker_agent.program, "codex");
    assert!(config.default_tests_gate);
    assert!(config.default_review_gate);
    assert_eq!(
        config.coordinator_prompt,
        "Plan tightly and verify every change."
    );
    // Out-of-range steppers clamp.
    for _ in 0..40 {
        state.orchestration_step(OrchestrationNumber::Concurrency, 1);
    }
    assert_eq!(state.orchestration_config().max_concurrent, 16);
    for _ in 0..40 {
        state.orchestration_step(OrchestrationNumber::Concurrency, -1);
    }
    assert_eq!(state.orchestration_config().max_concurrent, 1);
    // An empty prompt edit leaves the stored prompt alone.
    state.orchestration_set_prompt("   ");
    assert_eq!(
        state.orchestration_config().coordinator_prompt,
        "Plan tightly and verify every change."
    );
}

#[test]
fn approving_on_the_page_passes_the_task_and_the_run_ledger_opens() {
    use lumen_orchestration::model::{AcceptanceSpec, Criterion, GateSpec, TaskSpec, TaskState};

    let (mut state, _dir) = fresh_state("orch-spec");
    let data = state.data_dir().to_path_buf();
    let work = data.join("work");
    std::fs::create_dir_all(&work).expect("workspace");
    let (shell, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    let spec = TaskSpec {
        id: "a".to_owned(),
        title: "Task A".to_owned(),
        prompt: "do a".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: vec![GateSpec::Spec(AcceptanceSpec {
            criteria: vec![
                Criterion {
                    text: "the command ends well".to_owned(),
                    check: vec![shell.to_owned(), flag.to_owned(), "exit 0".to_owned()],
                },
                Criterion {
                    text: "it reads well".to_owned(),
                    check: Vec::new(),
                },
            ],
            ..AcceptanceSpec::default()
        })],
        max_retries: None,
        timeout_secs: None,
    };
    let mut orchestrator = lumen_orchestration::Orchestrator::open(&data);
    let run_id = orchestrator
        .start_with_specs("goal", None, None, vec![spec], work)
        .expect("run")
        .meta
        .id;
    orchestrator
        .mark_done(&run_id, "a", true, None)
        .expect("checks");
    state.open_orchestration_page();
    assert!(
        state
            .orchestration_view_run()
            .and_then(|run| run.task("a"))
            .is_some_and(|task| task.waits_for_person())
    );
    state.orchestration_decide_gate("a", true);
    assert_eq!(
        state
            .orchestration_view_run()
            .and_then(|run| run.task("a"))
            .map(|task| task.state),
        Some(TaskState::Passed)
    );

    // The engine wrote the run's ledger in the form the Evidence page reads.
    state.orchestration_open_ledger();
    let judged: Vec<(u32, bool, String)> = state
        .evidence_records()
        .iter()
        .filter_map(|record| match &record.item {
            EvidenceItem::Criterion {
                number, passed, by, ..
            } => Some((*number, *passed, by.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        judged,
        [
            (1, true, "check".to_owned()),
            (2, true, "person".to_owned())
        ]
    );
    // A run has no transcript to draft a skill from.
    let session = state.evidence_session().map(str::to_owned);
    assert!(session.is_some_and(|session| !state.can_save_as_skill(&session)));
}

#[test]
fn coordinator_approvals_setting_gates_coordinator_answers_and_user_answers_first() {
    let (mut state, _dir) = fresh_state("orch-approvals");
    let data = state.data_dir().to_path_buf();
    assert!(!state.orchestration_config().coordinator_approvals);
    let mut orchestrator = lumen_orchestration::Orchestrator::open(&data);
    let spec = lumen_orchestration::TaskSpec {
        id: "a".to_owned(),
        title: "Task A".to_owned(),
        prompt: "do a".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    };
    let run = orchestrator
        .start_with_specs("goal", None, None, vec![spec], data.join("work"))
        .expect("run");
    let run_id = run.meta.id;
    let first = orchestrator
        .request_permission(&run_id, "a", "touch x", "need a file")
        .expect("request");
    let second = orchestrator
        .request_permission(&run_id, "a", "touch y", "need another")
        .expect("request");
    state.open_orchestration_page();
    assert_eq!(state.orchestration_pending_permissions().len(), 2);
    // Off: the coordinator is refused; the setting then lets it answer.
    assert!(
        orchestrator
            .decide_permission(
                &run_id,
                &first.id,
                true,
                lumen_orchestration::Decider::Coordinator,
                "ok"
            )
            .is_err()
    );
    state.orchestration_set_coordinator_approvals(true);
    assert!(state.orchestration_config().coordinator_approvals);
    orchestrator
        .decide_permission(
            &run_id,
            &first.id,
            true,
            lumen_orchestration::Decider::Coordinator,
            "needed for the task",
        )
        .expect("coordinator answer");
    // The user answering the same request afterwards changes nothing; the other one is allowed.
    state.orchestration_refresh();
    state.orchestration_answer_permission(&first.id, false);
    state.orchestration_answer_permission(&second.id, false);
    let shown = state.orchestration_view_run().expect("run");
    use lumen_orchestration::PermissionStatus;
    assert_eq!(shown.permissions[0].status, PermissionStatus::Allowed);
    assert_eq!(shown.permissions[1].status, PermissionStatus::Denied);
    assert!(state.orchestration_pending_permissions().is_empty());
}

#[cfg(unix)]
#[test]
fn a_done_report_is_answered_before_its_tests_gate_has_run() {
    use lumen_orchestration::model::{GateSpec, TaskSpec, TaskState};

    let (mut state, dir) = fresh_state("orch-gate");
    let mut engine = lumen_orchestration::Orchestrator::open(state.data_dir());
    let spec = TaskSpec {
        id: "a".to_owned(),
        title: "a".to_owned(),
        prompt: "a".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: vec![GateSpec::Tests {
            command: ["sleep", "3"].map(str::to_owned).to_vec(),
        }],
        max_retries: Some(0),
        timeout_secs: None,
    };
    let run = engine
        .start_with_specs("goal", None, None, vec![spec], dir.to_path_buf())
        .expect("run");
    let asked = Instant::now();
    let reply = state.ipc_dispatch(
        "orchestration.done",
        &serde_json::json!({"run": run.meta.id, "task": "a"}),
    );
    assert!(reply.is_ok(), "{reply:?}");
    assert!(
        asked.elapsed() < Duration::from_secs(3),
        "the reply waited for the gate"
    );
    let task_state = || {
        engine
            .run(&run.meta.id)
            .ok()
            .and_then(|run| run.task("a").map(|task| task.state))
    };
    assert_eq!(task_state(), Some(TaskState::Verifying));
    let deadline = Instant::now() + Duration::from_secs(30);
    while task_state() != Some(TaskState::Passed) && Instant::now() < deadline {
        state.tick();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(task_state(), Some(TaskState::Passed));
}

#[cfg(unix)]
#[test]
fn resume_and_cancel_end_a_stubborn_leftover_off_the_ui_thread() {
    use lumen_common::proc::{GroupState, group_state, machine_id, process_start};
    use lumen_orchestration::model::{Dispatch, DispatchStatus, Event, TaskSpec, TaskState};

    for verb in ["orchestration.recover", "orchestration.cancel"] {
        let (mut state, dir) = fresh_state("orch-stubborn");
        let mut engine = lumen_orchestration::Orchestrator::open(state.data_dir());
        let spec = TaskSpec {
            id: "a".to_owned(),
            title: "a".to_owned(),
            prompt: "a".to_owned(),
            deps: Vec::new(),
            agent: "true".to_owned(),
            gates: Vec::new(),
            max_retries: Some(0),
            timeout_secs: None,
        };
        let run_id = engine
            .start_with_specs("goal", None, None, vec![spec], dir.to_path_buf())
            .expect("run")
            .meta
            .id;
        // The leftover ends only once the test releases it: a call that waited for its end
        // would come back after the kill, with the process gone.
        let (ready, release) = (dir.join("ready"), dir.join("release"));
        let mut command = lumen_common::proc::command("/bin/sh");
        command.args([
            "-c",
            &format!(
                "trap 'while [ ! -f \"{release}\" ]; do sleep 0.05; done; exit 0' TERM; : > \"{ready}\"; \
                 while :; do sleep 0.05; done",
                release = release.display(),
                ready = ready.display()
            ),
        ]);
        let mut leftover = lumen_common::proc::spawn_group(&mut command).expect("spawn");
        let pid = leftover.id();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let started = process_start(pid);
        engine
            .store()
            .with_lock(|store| {
                let mut task = store.load_run(&run_id)?.tasks[0].clone();
                task.state = TaskState::Running;
                task.attempts = 1;
                task.dispatches = vec![Dispatch {
                    id: "d-left".to_owned(),
                    task_id: "a".to_owned(),
                    status: DispatchStatus::Running,
                    pid: Some(pid),
                    pid_started: started.clone(),
                    host: machine_id().to_owned(),
                    ..Dispatch::default()
                }];
                store.append_event(&run_id, &Event::TaskUpdated { task })
            })
            .expect("record");
        let waiter = std::thread::spawn(move || leftover.wait());

        let reply = state.ipc_dispatch(verb, &serde_json::json!({ "run": run_id }));
        assert!(reply.is_ok(), "{reply:?}");
        state.tick();
        assert_eq!(
            group_state(pid, started.as_ref()),
            GroupState::Running,
            "{verb} or the tick waited for the process"
        );
        std::fs::write(&release, "").expect("release");
        let deadline = Instant::now() + Duration::from_secs(30);
        while group_state(pid, started.as_ref()) != GroupState::Gone && Instant::now() < deadline {
            state.tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            group_state(pid, started.as_ref()),
            GroupState::Gone,
            "{verb}"
        );
        assert!(waiter.join().is_ok());
    }
}

/// A report over the endpoint keeps the task's work in git, so a worker records it and the
/// window thread only carries on from the answer.
#[cfg(unix)]
#[test]
fn a_report_over_the_endpoint_is_recorded_off_the_window_thread() {
    use lumen_platform::ipc::{Client, Server};

    let dir = lumen_common::testutil::short_temp_dir();
    let data = dir.join("d");
    let work = dir.join("w");
    std::fs::create_dir_all(&work).expect("workspace");
    let mut state = State::new_with_data_dir(data);
    state.app.platform.ipc = Server::start(&state.host.data_dir, "9.9.9").ok();
    let data = state.host.data_dir.clone();
    let mut task = lumen_orchestration::TaskSpec {
        id: "a".to_owned(),
        title: "a".to_owned(),
        prompt: "a".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    };
    task.prompt.push_str(" by hand");
    let run_id = lumen_orchestration::Orchestrator::open(&data)
        .start_with_specs("goal", None, None, vec![task], work)
        .expect("run")
        .meta
        .id;
    let client = std::thread::spawn(move || {
        let mut client = Client::connect(&data).expect("connect");
        client
            .call(
                "orchestration.done",
                serde_json::json!({ "run": run_id, "task": "a", "ok": true }),
            )
            .expect("done")
    });
    let started = Instant::now();
    let mut on_worker = false;
    while !client.is_finished() || !state.app.platform.ipc_workers.is_empty() {
        state.serve_ipc_calls();
        on_worker |= !state.app.platform.ipc_workers.is_empty();
        state.poll_ipc_workers();
        assert!(started.elapsed() < Duration::from_secs(30), "no reply");
        std::thread::sleep(Duration::from_millis(2));
    }
    let reply = client.join().expect("client thread");
    assert!(on_worker, "answered on the window thread");
    assert_eq!(reply["tasks"][0]["state"], "passed", "{reply}");
}
