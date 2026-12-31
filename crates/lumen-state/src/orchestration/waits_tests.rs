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

#[cfg(unix)]
#[test]
fn a_run_that_waits_for_an_answer_too_still_says_that_a_quit_stopped_it() {
    use lumen_common::testutil::{is_pid_alive, wait_for};
    use lumen_orchestration::model::{AcceptanceSpec, Criterion, GateSpec, SpecVerifier};
    use lumen_orchestration::{AgentConfig, AgentKind, Orchestrator, TaskSpec};

    let dir = TestDir::with_prefix("lumen-waits", "quit-both");
    let (data, work) = (dir.join("data"), dir.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    // A repository: each task works in a worktree of its own, side by side.
    std::fs::write(work.join("a.txt"), "a\n").unwrap();
    lumen_common::testutil::init_repo(&work);
    lumen_common::testutil::git(&work, &["add", "-A"]);
    lumen_common::testutil::git(&work, &["commit", "-q", "-m", "init"]);
    let mut engine = Orchestrator::open(&data);
    let mut config = engine.config().clone();
    config.worker_kind = AgentKind::Command;
    // The first task is done at once and waits for a person; the second works on.
    let worker = "[ \"$LUMEN_ORCHESTRATION_TASK_ID\" = judged ] && { echo work > new.txt; exit 0; }; \
                  sleep 600 & echo \"$$ $!\" > \"$LUMEN_ORCHESTRATION_DATA_DIR/../work/pids\"; wait";
    config.worker_agent = AgentConfig::new("sh", &["-c", worker]);
    engine.save_config(config).unwrap();
    let spec = |id: &str, gates: Vec<GateSpec>| TaskSpec {
        id: id.to_owned(),
        title: id.to_owned(),
        prompt: id.to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates,
        max_retries: None,
        timeout_secs: None,
    };
    let judged = GateSpec::Spec(AcceptanceSpec {
        criteria: vec![Criterion {
            text: "reads well".to_owned(),
            check: Vec::new(),
        }],
        verify: SpecVerifier::Person,
        ..AcceptanceSpec::default()
    });
    let tasks = vec![spec("judged", vec![judged]), spec("working", Vec::new())];
    let run = engine
        .start_with_specs("goal", Some(&work), None, tasks, work.clone())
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
    wait_for("the second task's agent", || pids().len() == 2);
    let waits = || lumen_orchestration::Store::new(&data).person_waits();
    wait_for("the first task to wait for a person", || {
        waits().iter().any(|wait| wait.tasks == ["judged"])
    });
    assert!(!state.allow_close(), "a working agent is running work");
    state.confirm_accept();
    assert!(state.close_requested());
    drop(state);
    wait_for("the agent to be gone", || {
        !pids().into_iter().any(is_pid_alive)
    });

    // The next start: one entry for the run, which names both.
    lumen_orchestration::quit::reopen(&data);
    let mut next = State::new_with_data_dir(data.clone());
    assert!(next.orchestration_note_waits());
    let told: Vec<&str> = next
        .attention
        .inbox
        .iter()
        .map(|entry| entry.body.as_str())
        .collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].contains("Tasks waiting for you: judged"),
        "{told:?}"
    );
    assert!(told[0].contains("Resume continues it"), "{told:?}");
    assert!(told[0].contains("Tasks left: working"), "{told:?}");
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
