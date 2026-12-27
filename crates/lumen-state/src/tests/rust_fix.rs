//! Regressions of gates reported over the control endpoint.

#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
use super::support::*;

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
