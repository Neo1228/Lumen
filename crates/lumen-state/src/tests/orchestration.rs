//! Orchestration state tests: settings edits persist to `config.json`, the dashboard reads the
//! JSONL store, recovery requeues interrupted tasks and the page opens from the palette keyword.

use super::support::*;
use crate::*;

#[test]
fn settings_edit_and_persist_orchestration_config() {
    let (mut state, _dir) = fresh_state("orch-settings");
    let defaults = state.orchestration_config();
    assert_eq!(defaults.max_concurrent, 3);
    state.settings_select_pane(SettingsPane::Orchestration);
    assert_eq!(state.settings_ui().pane(), SettingsPane::Orchestration);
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
fn dashboard_reads_runs_and_recovers_interrupted_tasks() {
    let (mut state, dir) = fresh_state("orch-dashboard");
    let data = state.data_dir().to_path_buf();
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
        .start_with_specs("dashboard goal", None, None, vec![spec], data.join("work"))
        .expect("run");
    let run_id = run.meta.id.clone();
    state.open_orchestration_page();
    assert_eq!(state.page(), Some(PageKind::Orchestration));
    let shown = state.orchestration_view_run().expect("shown run");
    assert_eq!(shown.meta.id, run_id);
    assert_eq!(state.orchestration_runs().len(), 1);
    // Simulate a crash mid-task, then recover from the dashboard.
    lumen_orchestration::Store::new(&data)
        .with_lock(|store| {
            let mut run = store.load_run(&run_id)?;
            lumen_orchestration::graph::start_dispatch(
                &mut run,
                "a",
                lumen_orchestration::DispatchKind::Worker,
                "/tmp/w",
                "br",
                "fake",
                "d1",
                1,
            );
            let task = run.task("a").cloned().ok_or("missing task")?;
            store.append_event(&run_id, &lumen_orchestration::Event::TaskUpdated { task })?;
            Ok(())
        })
        .expect("crash");
    state.orchestration_recover();
    assert_eq!(state.orchestration_recovered(), ["a".to_owned()]);
    let after = state.orchestration_view_run().expect("run");
    assert_eq!(
        after.task("a").map(|task| task.state),
        Some(lumen_orchestration::TaskState::Ready)
    );
    let _ = dir;
}

#[test]
fn scene_fixture_shows_a_task_graph_with_states() {
    let (mut state, _dir) = fresh_state("orch-scene");
    state.scene_orchestration_fixture();
    assert_eq!(state.page(), Some(PageKind::Orchestration));
    let run = state.orchestration_view_run().expect("fixture run");
    assert_eq!(run.tasks.len(), 4);
    let states: Vec<_> = run.tasks.iter().map(|task| task.state).collect();
    assert!(states.contains(&lumen_orchestration::TaskState::Passed));
    assert!(states.contains(&lumen_orchestration::TaskState::Review));
    assert!(states.contains(&lumen_orchestration::TaskState::Failed));
    assert!(states.contains(&lumen_orchestration::TaskState::Pending));
    assert_eq!(run.messages.len(), 1);
}

#[test]
fn nesting_field_commits_valid_numbers_and_restores_invalid_text() {
    let (mut state, _dir) = fresh_state("orch-depth-field");
    state.settings_select_pane(SettingsPane::Orchestration);
    assert_eq!(
        state.settings_ui().text(SettingsField::OrchestrationDepth),
        "4"
    );
    state.orchestration_commit_depth_text(" 6 ");
    assert_eq!(state.orchestration_config().max_worker_depth, 6);
    // Out of range clamps; text that is not a positive integer restores the stored value.
    state.orchestration_commit_depth_text("99");
    assert_eq!(state.orchestration_config().max_worker_depth, 8);
    for bad in ["0", "-3", "two", ""] {
        state.orchestration_commit_depth_text(bad);
        assert_eq!(state.orchestration_config().max_worker_depth, 8, "{bad}");
        assert_eq!(
            state.settings_ui().text(SettingsField::OrchestrationDepth),
            "8"
        );
    }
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
    let run_id = run.meta.id.clone();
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
