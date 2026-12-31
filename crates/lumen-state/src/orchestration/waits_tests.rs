//! A run that waits for a person is told outside the page, once.

use crate::State;
use lumen_common::testutil::TestDir;

#[cfg(unix)]
#[test]
fn closing_asks_ends_the_agents_and_the_next_start_says_the_run_waits() {
    use lumen_common::testutil::{is_pid_alive, wait_for};
    use lumen_orchestration::{AgentConfig, AgentKind, Orchestrator, TaskSpec};

    let dir = TestDir::with_prefix("lumen-waits", "quit");
    let (data, work) = (dir.join("data"), dir.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    let mut engine = Orchestrator::open(&data);
    let mut config = engine.config().clone();
    config.worker_kind = AgentKind::Command;
    config.worker_agent =
        AgentConfig::new("sh", &["-c", "sleep 600 & echo \"$$ $!\" > pids; wait"]);
    engine.save_config(config).unwrap();
    let spec = TaskSpec {
        id: "a".to_owned(),
        title: "a".to_owned(),
        prompt: "a".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    };
    let run = engine
        .start_with_specs("goal", None, None, vec![spec], work.clone())
        .unwrap()
        .meta
        .id;

    let mut state = State::new_with_data_dir(data.clone());
    state.orchestration_drive(&run);
    let pids = || -> Vec<u32> {
        std::fs::read_to_string(work.join("pids"))
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|pid| pid.parse().ok())
            .collect()
    };
    wait_for("the agent", || pids().len() == 2);
    assert!(!state.allow_close(), "a working agent is running work");
    let body = state.confirm_state().map(|confirm| confirm.body.clone());
    let body = body.unwrap_or_default();
    assert!(
        body.contains("Orchestration agents still at work: 1"),
        "{body}"
    );
    state.confirm_accept();
    assert!(state.close_requested());
    drop(state);
    wait_for("the agent to be gone", || {
        !pids().into_iter().any(is_pid_alive)
    });

    // The next start.
    lumen_orchestration::quit::reopen(&data);
    let mut next = State::new_with_data_dir(data);
    assert!(next.orchestration_note_waits());
    let told: Vec<&str> = next
        .attention
        .inbox
        .iter()
        .map(|entry| entry.body.as_str())
        .collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("Resume continues it"), "{told:?}");
    assert!(!next.orchestration_note_waits(), "told once");
}

#[test]
fn a_waiting_run_reaches_the_inbox_once_and_leaves_when_answered() {
    let dir = TestDir::with_prefix("lumen-waits", "inbox");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.orchestration_seed_held_run().unwrap();
    assert!(state.orchestration_note_waits());
    assert!(!state.orchestration_note_waits(), "nothing new");
    let unread = |state: &State| state.attention_items().len();
    assert_eq!(state.unread_count(), 1);
    assert_eq!(unread(&state), 1, "counted once");

    for task in ["first", "joined", "paid"] {
        state.orchestration_cancel_waiting_for_test(task);
    }
    state.orchestration_note_waits();
    assert_eq!(state.unread_count(), 0);
}
