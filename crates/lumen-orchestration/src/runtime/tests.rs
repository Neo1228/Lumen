//! Tests of the engine that look inside it.

#![allow(clippy::expect_used, reason = "test assertions")]

use super::*;

fn one_task(tag: &str) -> (PathBuf, Orchestrator, String) {
    let dir = std::env::temp_dir().join(format!("lumen-orch-{tag}-{}", fresh_id("t")));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let mut orch = Orchestrator::open(&dir);
    let spec = TaskSpec {
        id: "a".to_owned(),
        title: "a".to_owned(),
        prompt: "a".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: Some(1),
        timeout_secs: None,
    };
    let run = orch
        .start_with_specs("goal", None, None, vec![spec], dir.clone())
        .expect("run");
    (dir, orch, run.meta.id)
}

#[test]
fn an_exit_after_done_does_not_overrule_the_report() {
    let (dir, mut orch, run_id) = one_task("late-exit");
    let mut run = orch.run(&run_id).expect("run");
    graph::start_dispatch(&mut run, "a", DispatchKind::Worker, "", "", "w", "d-1", 1);
    let task = run.task("a").expect("task").clone();
    orch.store
        .append_event(&run_id, &Event::TaskUpdated { task })
        .expect("append");
    orch.mark_done(&run_id, "a", false, Some("no"))
        .expect("done");
    orch.handle_finished(&Finished {
        ticket: None,
        run_id: run_id.clone(),
        dispatch_id: "d-1".to_owned(),
        task_id: "a".to_owned(),
        output: AgentOutput {
            code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
            timed_out: false,
            usage: None,
            session: None,
            blocked: None,
        },
        taken: results::Taken::Nothing,
    })
    .expect("finished");
    let run = orch.run(&run_id).expect("run");
    assert_eq!(run.task("a").map(|task| task.state), Some(TaskState::Ready));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_idle_run_does_not_grow_its_log_and_survives_a_torn_line() {
    let (dir, mut orch, run_id) = one_task("log");
    let path = orch.store.events_path(&run_id).expect("path");
    let size = || std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    let before = size();
    orch.poll(&run_id).expect("poll");
    assert_eq!(size(), before);
    let mut log = std::fs::read(&path).expect("log");
    log.extend_from_slice(b"{\"half");
    std::fs::write(&path, log).expect("tear");
    orch.cancel(&run_id, None).expect("cancel");
    assert_eq!(
        orch.run(&run_id).expect("run").task("a").map(|t| t.state),
        Some(TaskState::Cancelled)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_result_that_meets_a_locked_store_is_applied_on_the_next_step() {
    let (dir, mut orch, run_id) = one_task("busy");
    let mut run = orch.run(&run_id).expect("run");
    graph::start_dispatch(&mut run, "a", DispatchKind::Worker, "", "", "w", "d-1", 1);
    let task = run.task("a").expect("task").clone();
    orch.store
        .append_event(&run_id, &Event::TaskUpdated { task })
        .expect("append");
    orch.tx
        .send(Report::Agent(Finished {
            ticket: None,
            run_id: run_id.clone(),
            dispatch_id: "d-1".to_owned(),
            task_id: "a".to_owned(),
            output: AgentOutput {
                code: Some(0),
                stdout: r#"{"status":"ok","summary":"built"}"#.to_owned(),
                stderr: String::new(),
                timed_out: false,
                usage: None,
                session: None,
                blocked: None,
            },
            taken: results::Taken::Nothing,
        }))
        .expect("queue");
    let lock = dir.join("orchestration").join(".lock");
    let held = lumen_common::fslock::lock_file(&lock, Duration::from_secs(1)).expect("lock");
    let err = orch.poll(&run_id).expect_err("locked");
    assert!(err.is_transient(), "{err}");
    assert!(!orch.idle(&run_id), "the result is still owed");
    drop(held);
    let run = orch.poll(&run_id).expect("retried");
    assert_eq!(
        run.task("a").map(|task| task.state),
        Some(TaskState::Passed)
    );
    assert!(orch.idle(&run_id));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_log_past_its_cap_is_compacted_and_stays_readable_and_cancellable() {
    let (dir, mut orch, run_id) = one_task("cap");
    let path = orch.store.events_path(&run_id).expect("path");
    let mut task = orch.run(&run_id).expect("run").tasks[0].clone();
    for round in 0..30 {
        task.prompt = format!("{round}:{}", "p".repeat(400_000));
        let task = task.clone();
        orch.store
            .with_lock(|store| store.append_event(&run_id, &Event::TaskUpdated { task }))
            .expect("append");
        let run = orch.run(&run_id).expect("read back");
        assert!(run.tasks[0].prompt.starts_with(&format!("{round}:")));
    }
    assert!(std::fs::metadata(&path).expect("log").len() <= 8 * 1024 * 1024);
    orch.cancel(&run_id, None).expect("cancel");
    assert!(orch.store.cancel_requested(&run_id, "a"));
    // The mark stands without a replayable log: a live agent can still be stopped.
    std::fs::write(&path, b"garbage\n").expect("damage");
    assert!(orch.run(&run_id).is_err());
    assert!(orch.store.cancel_requested(&run_id, "a"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recording_a_report_runs_no_gate_until_it_is_resumed() {
    let dir = std::env::temp_dir().join(format!("lumen-orch-gate-{}", fresh_id("t")));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let mut orch = Orchestrator::open(&dir);
    let spec = TaskSpec {
        id: "a".to_owned(),
        title: "a".to_owned(),
        prompt: "a".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: vec![GateSpec::Tests {
            command: ["git", "init", "-q", "gate-ran"]
                .map(str::to_owned)
                .to_vec(),
        }],
        max_retries: Some(0),
        timeout_secs: None,
    };
    let run = orch
        .start_with_specs("goal", None, None, vec![spec], dir.clone())
        .expect("run");
    let (run, next) = orch
        .record_done(&run.meta.id, "a", true, None)
        .expect("record");
    let marker = dir.join("gate-ran");
    assert!(!marker.exists(), "recording must not run the command");
    assert_eq!(
        run.task("a").map(|task| task.state),
        Some(TaskState::Verifying)
    );
    let run = orch.resume(next.expect("a gate is owed")).expect("resume");
    assert!(marker.exists());
    assert_eq!(
        run.task("a").map(|task| task.state),
        Some(TaskState::Passed)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn errors_say_what_went_wrong_by_type_not_by_wording() {
    let (dir, mut orch, run_id) = one_task("typed");
    let bad = TaskSpec {
        id: "b".to_owned(),
        title: String::new(),
        prompt: String::new(),
        deps: vec!["unknown-task".to_owned()],
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    };
    assert!(matches!(
        orch.add_task(&run_id, bad),
        Err(OrchestrationError::Invalid(_))
    ));
    assert!(matches!(
        orch.run("r-none"),
        Err(OrchestrationError::NotFound(_))
    ));
    let config = dir.join("orchestration").join("config.json");
    std::fs::write(&config, "{broken").expect("damage");
    orch.reload_config();
    let kept = lumen_core::fsutil::corrupt_copy_path(&config);
    assert_eq!(std::fs::read_to_string(kept).expect("kept"), "{broken");
    let _ = std::fs::remove_dir_all(dir);
}
