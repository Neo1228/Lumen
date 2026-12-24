//! One test per defect of the parallel-worktree and first-run flow audits (state side).

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lumen_provider::ChatEvent;

use super::support::*;
use crate::chat::MAX_PENDING_PROMPTS;
use crate::*;

type Folders = Arc<Mutex<Vec<PathBuf>>>;

/// A state in `workspace` with a model that records the folder of every turn.
fn chat_state(tag: &str) -> (State, TestDir, Folders) {
    let (mut state, dir) = fresh_state(tag);
    let folders = Folders::default();
    let seen = Arc::clone(&folders);
    assert!(
        state.add_fake_model("fake", "fake-model", move |request, emit| {
            if let Ok(mut folders) = seen.lock() {
                folders.push(request.cwd.clone());
            }
            emit(ChatEvent::Done { text: "ok".into() });
        })
    );
    state.provider = "fake".into();
    state.model = "fake-model".into();
    (state, dir, folders)
}

fn texts(state: &State, id: &str) -> Vec<String> {
    state
        .sessions
        .iter()
        .find(|session| session.id == id)
        .map(|session| session.messages.iter().map(|m| m.text.clone()).collect())
        .unwrap_or_default()
}

fn active_id(state: &State) -> String {
    state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default()
}

#[test]
fn a_queued_prompt_runs_in_its_own_session_and_folder() {
    let (mut state, dir, folders) = chat_state("queued-home");
    let first = state.cwd.clone();
    let session = active_id(&state);
    state.simulate_turn(Some((state.active_index(), 0)));
    state.draft = "follow up".into();
    assert!(state.queue_composer_draft());
    let other = dir.join("other");
    fs::create_dir_all(&other).expect("folder");
    state.set_workspace(&other);
    state.new_session();
    let looking_at = active_id(&state);
    state.end_simulated_turn();
    wait_for(&mut state, |s| !s.busy() && s.turn.queue.is_empty());
    assert_eq!(folders.lock().expect("lock").as_slice(), [first]);
    assert!(texts(&state, &session).contains(&"follow up".to_owned()));
    assert_eq!(active_id(&state), looking_at, "the view did not jump");
    assert_eq!(
        state.cwd,
        lumen_core::paths::canonicalize(&other).expect("folder")
    );
}

#[test]
fn a_new_session_does_not_stop_the_running_turn() {
    let (mut state, _dir, _) = chat_state("keep-running");
    let running = active_id(&state);
    state.simulate_turn(Some((state.active_index(), 0)));
    state.new_session();
    assert!(state.busy());
    assert!(!state.turn_is_here());
    state.handle_key(lumen_input::KeyInput::Escape);
    assert!(state.busy(), "Escape in another chat does not stop it");
    let slot = state.turn.slot().expect("slot");
    assert_eq!(state.sessions[slot.0].id, running);
    state.delete_current_now(false);
    assert!(state.busy(), "deleting another chat leaves the turn alone");
}

#[test]
fn a_running_turn_is_reported_in_its_own_folder_and_session() {
    let (mut state, dir, _) = chat_state("attribution");
    let first = state.cwd.clone();
    let session = active_id(&state);
    state.simulate_turn(Some((state.active_index(), 0)));
    let other = dir.join("other");
    fs::create_dir_all(&other).expect("folder");
    state.set_workspace(&other);
    state.new_session();
    assert_eq!(state.turn_folder(), first);
    assert_eq!(
        state
            .turn_session_index()
            .map(|i| state.sessions[i].id.clone()),
        Some(session)
    );
}

#[test]
fn stop_holds_the_queue_and_the_stopped_reply_can_be_retried() {
    let (mut state, _dir, folders) = chat_state("stop-holds");
    assert!(state.send_prompt_text("first"));
    state.draft = "second".into();
    assert!(state.queue_composer_draft());
    state.stop();
    wait_for(&mut state, |s| s.ready_for_turn());
    for _ in 0..5 {
        state.tick();
    }
    assert_eq!(state.chat_queued_count(), 1, "the follow-up stays queued");
    assert!(state.can_retry_last_turn());
    assert!(state.send_queued_now(0));
    wait_for(&mut state, |s| !s.busy());
    assert_eq!(state.chat_queued_count(), 0);
    assert!(folders.lock().expect("lock").len() <= 2);
}

#[test]
fn a_queued_review_note_is_not_marked_sent_until_its_turn_starts() {
    let (mut state, _dir, _) = chat_state("queued-note");
    state.simulate_turn(Some((state.active_index(), 0)));
    let session = active_id(&state);
    assert!(state.queue_prompt("notes".into(), Some(session), vec![7]));
    assert!(state.note_queued(7));
    assert!(state.remove_queued(0));
    assert!(!state.note_queued(7));
}

#[test]
fn a_full_queue_refuses_instead_of_dropping_the_oldest() {
    let (mut state, _dir, _) = chat_state("queue-full");
    state.simulate_turn(Some((state.active_index(), 0)));
    let mut accepted = 0;
    while state.queue_prompt(format!("{accepted}"), None, Vec::new()) {
        accepted += 1;
    }
    assert_eq!(accepted, MAX_PENDING_PROMPTS);
    assert_eq!(state.turn.queue.front().map(|p| p.text.as_str()), Some("0"));
}

#[test]
fn add_key_brings_the_masked_field_into_view() {
    let (mut state, _dir) = fresh_state("key-form");
    state.accounts_open_key_form("openai");
    assert_eq!(state.settings_ui().pending_anchor(), Some("accounts-keys"));
    assert!(!state.settings_ui().keys_revealed());
}

#[test]
fn a_stopped_agent_screen_keeps_its_agent_and_offers_resume() {
    let (mut state, _dir) = fresh_state("agent-restore");
    state.show_restored(lumen_terminal::terminal_store::TerminalSnapshot {
        tab_id: "main".into(),
        cwd: state.cwd.display().to_string(),
        rows: 24,
        cols: 80,
        scrollback: Vec::new(),
        cursor: (0, 0),
        source: "restored-stopped".into(),
        pid: None,
        daemon_socket: String::new(),
        updated_unix: 0,
        remote: None,
        agent: Some(lumen_terminal::terminal_store::RestoredAgent {
            id: "claude".into(),
            session: Some("abc".into()),
            pane_key: "pane:primary:a1".into(),
        }),
    });
    assert_eq!(state.terminal_resume_agent(), Some("Claude"));
}
