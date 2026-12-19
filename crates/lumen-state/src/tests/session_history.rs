//! State tests: session fork, compact, history and rewind.

use std::fs;
use std::time::Duration;

use super::support::*;
use crate::model::*;
use crate::*;
use lumen_companion::cli_queue::CliRequest;
use lumen_input::KeyInput;

#[test]
fn session_fork_compact_tree_and_log_recovery_work() {
    let dir = fresh_dir("sessions-log");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let source_id = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert!(!source_id.is_empty());
    let forked = state.fork_session(Some("branch work"));
    assert_eq!(forked.as_deref(), Some("branch work"));
    let Some(active) = state.active_session() else {
        panic!("no active session");
    };
    assert_eq!(active.parent_id.as_deref(), Some(source_id.as_str()));
    assert_eq!(active.title, "branch work");
    assert!(state.session_tree_text().contains("branch work"));
    let base_len = active.messages.len();
    let titles: Vec<String> = (0..9)
        .map(|i| format!("message {i} with enough text to compact"))
        .collect();
    if let Some(session) = state.active_session_mut() {
        for title in &titles {
            session.messages.push(Msg::user(title.clone()));
            session
                .messages
                .push(Msg::assistant(format!("reply {title}")));
        }
    }
    assert!(state.compact_current("keep decisions"));
    let Some(active) = state.active_session() else {
        panic!("no active session");
    };
    assert!(active.messages.len() < base_len + 18);
    assert!(
        active.messages[0]
            .text
            .contains("Compacted earlier session context")
    );
    assert!(active.messages[0].text.contains("keep decisions"));
    state.save();
    let log_path = dir.join("sessions.log.jsonl");
    assert!(fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0) > 0);
    let _ = fs::write(dir.join("sessions.json"), "{not valid json");
    let recovered = State::new_with_data_dir(dir.to_path_buf());
    assert!(
        recovered
            .sessions
            .iter()
            .any(|session| session.title == "branch work"),
        "recovered sessions={:?}",
        recovered
            .sessions
            .iter()
            .map(|s| &s.title)
            .collect::<Vec<_>>()
    );
    assert!(
        recovered.status.contains("Recovered"),
        "status={}",
        recovered.status
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn queued_prompt_survives_busy_and_routes_to_session() {
    let dir = fresh_dir("queued-session");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    state.new_session();
    let target_id = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    state.active = state.sessions.len().saturating_sub(1);
    assert_ne!(
        state.active_session().map(|s| s.id.clone()),
        Some(target_id.clone())
    );
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    state.simulate_turn(None);
    lumen_companion::cli_queue::enqueue(
        &state.data_dir,
        CliRequest::SendPrompt {
            text: "queued hello".into(),
            workspace: None,
            session: Some(target_id.clone()),
        },
    )
    .unwrap();
    state.tick();
    assert_eq!(state.turn.queue.len(), 1);
    assert_ne!(
        state.active_session().map(|s| s.id.clone()),
        Some(target_id.clone())
    );
    state.end_simulated_turn();
    state.tick();
    assert!(state.turn.queue.is_empty());
    assert_eq!(
        state.active_session().map(|s| s.id.clone()),
        Some(target_id)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn queued_prompt_rejects_missing_workspace_and_missing_session_is_reported() {
    let dir = fresh_dir("queue-invalid");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.cwd = dir.to_path_buf();
    lumen_companion::cli_queue::enqueue(
        &state.data_dir,
        CliRequest::SendPrompt {
            text: "do not run".into(),
            workspace: Some(dir.join("missing-workspace").to_string_lossy().into_owned()),
            session: None,
        },
    )
    .unwrap();
    state.force_queue_poll();
    state.tick();
    assert!(state.turn.queue.is_empty());
    assert_eq!(
        fs::canonicalize(&state.cwd).ok(),
        fs::canonicalize(&dir).ok()
    );
    assert!(
        state.active_session().is_some_and(|s| s
            .messages
            .iter()
            .any(|m| m.text.contains("workspace not found"))),
        "missing error notice"
    );
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    lumen_companion::cli_queue::enqueue(
        &state.data_dir,
        CliRequest::SendPrompt {
            text: "hello".into(),
            workspace: None,
            session: Some("missing-session-id".into()),
        },
    )
    .unwrap();
    state.force_queue_poll();
    state.tick();
    assert!(state.turn.queue.is_empty());
    assert!(
        state.active_session().is_some_and(|s| s
            .messages
            .iter()
            .any(|m| m.text.contains("missing-session-id"))),
        "missing session should be surfaced"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn undo_keys_never_mutate_history_and_draft_undo_redo_work() {
    let dir = fresh_dir("undo-safe");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let history_before = state
        .active_session()
        .map(|session| session.messages.len())
        .unwrap_or(0);
    state.handle_key(KeyInput::Text("a".into()));
    state.handle_key(KeyInput::Text("b".into()));
    state.handle_key(KeyInput::Text(" ".into()));
    state.handle_key(KeyInput::Text("c".into()));
    assert_eq!(state.draft, "ab c");
    // Typing coalesces per word: undo removes "c", then the space, then "ab".
    state.handle_key(KeyInput::Undo);
    assert_eq!(state.draft, "ab ");
    assert_eq!(
        state
            .active_session()
            .map(|s| s.messages.len())
            .unwrap_or(0),
        history_before,
        "Cmd+Z must not undo conversation history"
    );
    state.handle_key(KeyInput::Redo);
    assert_eq!(state.draft, "ab c");
    state.handle_key(KeyInput::Undo);
    state.handle_key(KeyInput::Undo);
    assert_eq!(state.draft, "ab");
    state.handle_key(KeyInput::Undo);
    assert_eq!(state.draft, "");
    state.handle_key(KeyInput::Undo);
    assert_eq!(state.status, "Nothing to undo");
    // Context menu swallows Undo without mutating draft or history.
    state.draft = "keep".into();
    state.cursor = 4;
    state.handle_context(10.0, 10.0, Some("session.0".into()));
    state.handle_key(KeyInput::Undo);
    assert!(state.context_menu.is_none());
    assert_eq!(state.draft, "keep");
    assert_eq!(state.status, "Nothing to undo");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn desktop_tick_picks_up_sessions_written_by_ask() {
    let (mut desktop, mut ask, _dir) = open_pair("tick-ingest");
    let ask_id = push_session_with(&mut ask, "from ask");
    ask.save();
    desktop.store.session_sync.last_poll = None;
    // The store is read on a worker: it lands on a later tick, and that tick reports the change.
    wait_for(&mut desktop, |s| s.sessions.iter().any(|s| s.id == ask_id));
}

#[test]
fn locally_deleted_session_is_not_resurrected_by_merge() {
    let (mut desktop, mut ask, dir) = open_pair("delete-stays");
    let doomed = push_session_with(&mut desktop, "doomed");
    desktop.save();
    ask.store.session_sync.last_poll = None;
    assert!(ask.ingest_external_sessions());
    desktop.sessions.retain(|s| s.id != doomed);
    desktop.active = 0;
    // The other writer still holds the session and saves something else.
    push_session_with(&mut ask, "other");
    ask.save();
    desktop.save();
    let ids = disk_ids(&dir.join("data"));
    assert!(!ids.contains(&doomed), "deleted session came back: {ids:?}");
}

#[test]
fn concurrent_writers_lose_no_session() {
    let dir = fresh_dir("many-writers");
    let data = dir.join("data");
    {
        let mut seed = State::new_with_data_dir(data.clone());
        seed.save();
    }
    let handles: Vec<_> = (0..4)
        .map(|writer| {
            let data = data.clone();
            std::thread::spawn(move || {
                let mut state = State::new_with_data_dir(data);
                state.set_external_polling(false);
                state.set_session_only_writer(writer != 0);
                // Four threads contend for the store lock; a holder that is not scheduled for a
                // moment on a loaded machine must not push a waiter past the 5 s best-effort
                // wait (after which it merges unserialized and can lose a session).
                state.store.lock_timeout = Duration::from_secs(120);
                let mut ids = Vec::new();
                for n in 0..5 {
                    ids.push(push_session_with(&mut state, &format!("w{writer}-{n}")));
                    state.save();
                }
                ids
            })
        })
        .collect();
    let mut expected = Vec::new();
    for handle in handles {
        expected.extend(handle.join().unwrap_or_default());
    }
    let ids = disk_ids(&data);
    for id in &expected {
        assert!(ids.contains(id), "lost session {id}; disk has {ids:?}");
    }
    assert_eq!(expected.len(), 20);
}

#[test]
fn new_session_ids_do_not_collide_across_states() {
    let (mut a, mut b, _dir) = open_pair("unique-ids");
    let first = push_session_with(&mut a, "a");
    let second = push_session_with(&mut b, "b");
    assert_ne!(first, second);
}

#[test]
fn slash_session_commands_route_and_persist() {
    let (mut state, dir) = fresh_state("slash-session");
    state.handle_command("/rename Release notes");
    assert_eq!(
        state.active_session().map(|s| s.title.as_str()),
        Some("Release notes")
    );
    assert!(state.status.contains("Renamed"), "{}", state.status);
    state.handle_command("/rename");
    assert!(last_system_text(&state).contains("Usage: /rename"));

    state.handle_command("/status");
    let text = last_system_text(&state);
    assert!(
        text.starts_with("Status:") && text.contains("mode="),
        "{text}"
    );

    state.handle_command("/usage");
    let text = last_system_text(&state);
    assert!(
        text.contains("tokens") && text.contains("cost"),
        "/usage must report token and cost totals: {text}"
    );

    state.handle_command("/compact");
    assert!(last_system_text(&state).contains("Nothing to compact"));
    for n in 0..10 {
        state.push_system(format!("note {n}"));
    }
    let before = state
        .active_session()
        .map(|s| s.messages.len())
        .unwrap_or(0);
    state.handle_command("/compact keep tests");
    let after = state
        .active_session()
        .map(|s| s.messages.len())
        .unwrap_or(0);
    assert!(after < before, "{before} -> {after}");

    let count = state.sessions.len();
    state.handle_command("/fork Branch A");
    assert_eq!(state.sessions.len(), count + 1);
    assert_eq!(
        state.active_session().map(|s| s.title.as_str()),
        Some("Branch A")
    );
    assert!(
        state
            .active_session()
            .is_some_and(|s| s.parent_id.is_some())
    );

    let reloaded = reload(&dir);
    assert!(reloaded.sessions.iter().any(|s| s.title == "Branch A"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn code_wrap_toggles_per_block_and_resets_on_session_switch() {
    let (mut state, dir) = fresh_state("code-wrap");
    assert!(!state.code_wrap("a"));
    state.toggle_code_wrap("a");
    assert!(state.code_wrap("a") && !state.code_wrap("b"));
    state.toggle_code_wrap("a");
    assert!(!state.code_wrap("a"));
    state.toggle_code_wrap("a");
    state.new_session();
    assert!(!state.code_wrap("a"));
    state.select_session(1);
    assert!(!state.code_wrap("a"));
    let _ = fs::remove_dir_all(&dir);
}
