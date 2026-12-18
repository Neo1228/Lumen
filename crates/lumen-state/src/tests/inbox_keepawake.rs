//! State tests: keep-awake, automation pre-checks, session fork rows, inbox clearing and worker-sheet scroll.

use std::fs;

use lumen_integrations::keepawake::KeepAwakeMode;

use super::support::*;
use crate::model::*;
use crate::*;

#[test]
fn busy_keepawake_ignores_drafts_and_scans_but_follows_agent_turns() {
    let (mut state, dir) = fresh_state("busy-awake");
    state.set_keepawake_mode(KeepAwakeMode::Busy);
    state.draft_dirty = true;
    state.tree.pending_scans = 2;
    state.tick();
    assert!(
        state.keepawake_guard.is_none(),
        "drafts and file scans must not hold the machine awake"
    );
    state.simulate_turn(None);
    state.tick();
    assert!(state.keepawake_guard.is_some());
    state.end_simulated_turn();
    state.tick();
    assert!(state.keepawake_guard.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn automation_precheck_runs_off_the_ui_thread() {
    let (mut state, dir) = fresh_state("automation-job");
    let workspace = dir.join("workspace");
    state.automations.data_dir = state.data_dir.clone();
    let added = lumen_workspace::automations::add(
        &mut state.automations,
        "Slow check",
        "* * * * *",
        &workspace.display().to_string(),
        "hello",
        "while [ ! -e release ]; do sleep 0.01; done; exit 1",
    );
    let id = added.map(|a| a.id).unwrap_or_default();
    // The precheck parks until released: `run_automation` returning with the job pending proves it
    // does not run the precheck inline.
    let message = state.run_automation(&id);
    assert!(state.automation_job.is_some(), "precheck ran inline");
    assert_eq!(
        message.as_deref(),
        Ok(&*format!("Automation {id} · checking"))
    );
    assert!(state.run_automation(&id).is_err(), "second run must wait");
    release(&workspace);
    wait_for(&mut state, |s| s.automation_job.is_none());
    assert!(state.automation_job.is_none());
    assert!(
        state.status.contains("skipped_precheck"),
        "{}",
        state.status
    );
    let runs = lumen_workspace::automations::history(&state.data_dir, 5);
    assert_eq!(runs.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fork_session_at_keeps_messages_through_the_assistant_row() {
    let (mut state, dir) = fresh_state("fork-at");
    if let Some(session) = state.active_session_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("one"));
        session.messages.push(Msg::assistant("a1"));
        session.messages.push(Msg::user("two"));
        session.messages.push(Msg::assistant("a2"));
    }
    let source_id = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert!(!state.fork_session_at(0), "user rows are not fork points");
    assert!(!state.fork_session_at(9));
    assert_eq!(state.sessions.len(), 1);
    assert!(state.fork_session_at(1));
    let fork = state.active_session().cloned();
    assert_eq!(fork.as_ref().map(|s| s.messages.len()), Some(2));
    assert_eq!(fork.and_then(|s| s.parent_id), Some(source_id.clone()));
    let source = state.sessions.iter().find(|s| s.id == source_id);
    assert_eq!(
        source.map(|s| s.messages.len()),
        Some(4),
        "source is untouched"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clear_inbox_entry_removes_one_and_persists() {
    let (mut state, dir) = fresh_state("inbox-entry");
    state.push_inbox("a", "first", "turn", "s");
    state.push_inbox("b", "second", "turn", "s");
    let before = state.inbox.len();
    assert!(!state.clear_inbox_entry(before));
    let removed = state.inbox[0].body.clone();
    assert!(state.clear_inbox_entry(0));
    assert_eq!(state.inbox.len(), before - 1);
    assert!(state.inbox.iter().all(|entry| entry.body != removed));
    let reloaded = State::new_with_data_dir(state.data_dir.clone());
    assert_eq!(reloaded.inbox.len(), before - 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn worker_sheet_scroll_clamps_to_measured_content() {
    let (mut state, dir) = fresh_state("worker-measure");
    state.scene_multi_agent();
    state.open_worker_sheet(2);
    state.set_worker_sheet_content_height(300.0, 200.0);
    assert_eq!(state.max_worker_sheet_scroll(), 100.0);
    state.set_worker_sheet_content_height(100.0, 200.0);
    assert_eq!(state.max_worker_sheet_scroll(), 0.0);
    state.close_worker_sheet();
    state.open_worker_sheet(2);
    assert!(
        state.max_worker_sheet_scroll() > 0.0,
        "unmeasured falls back to the estimate"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn adding_an_automation_reports_a_failed_save() {
    let (mut state, dir) = fresh_state("automation-save-failed");
    // A regular file where the store directory should be: the save cannot create it.
    let blocker = dir.join("not-a-directory");
    fs::write(&blocker, "x").expect("write the blocker file");
    state.automations.data_dir = blocker;
    state.handle_automations_command("add Nightly --schedule '* * * * *' --prompt hello");
    assert!(
        state.status.kind().is_error() && state.status.text().contains("failed to create"),
        "a failed save must not read as success: {}",
        state.status
    );
    let _ = fs::remove_dir_all(&dir);
}
