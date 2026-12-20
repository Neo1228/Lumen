//! Round 7 live-QA regressions (state side).

use std::fs;
use std::sync::mpsc;

use lumen_provider::ChatEvent;

use super::support::*;
use crate::model::{Msg, RoleKind};
use crate::*;

fn streaming_state(tag: &str) -> (State, TestDir, mpsc::Sender<ChatEvent>) {
    let (mut state, dir) = fresh_state(tag);
    state.new_session();
    let index = state.active_index();
    if let Some(session) = state.sessions.get_mut(index) {
        session.messages.push(Msg::user("hello"));
        session.messages.push(Msg::assistant(""));
    }
    let msg_index = state.sessions[index].messages.len() - 1;
    let (tx, rx) = mpsc::channel::<ChatEvent>();
    state.script_turn((index, msg_index), rx);
    (state, dir, tx)
}

fn last_msg(state: &State) -> Msg {
    state
        .active_session()
        .and_then(|s| s.messages.last().cloned())
        .expect("last message")
}

#[test]
fn error_turn_shows_friendly_cause_without_thought_label() {
    let (mut state, dir, tx) = streaming_state("r7-error");
    let _ = tx.send(ChatEvent::Error(
        "API error: HTTP 500: upstream boom".into(),
    ));
    state.tick();
    let msg = last_msg(&state);
    assert!(msg.error);
    assert!(msg.text.contains("service is busy"), "{}", msg.text);
    assert!(msg.text.contains("HTTP 500"), "{}", msg.text);
    assert!(!msg.text.contains("401"));
    assert_eq!(
        msg.thought_secs, None,
        "no `Thought for` on an errored turn"
    );
    assert!(state.can_retry_last_turn());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn quitting_mid_turn_persists_the_partial_answer_as_interrupted() {
    let (state, dir, tx) = streaming_state("r7-quit");
    let data = dir.join("data");
    let _ = tx.send(ChatEvent::Delta("partial answer".into()));
    drop(state); // the exit path: `Drop` interrupts the turn and flushes
    let reopened = State::new_with_data_dir(data);
    let msg = reopened
        .sessions
        .iter()
        .flat_map(|s| s.messages.iter())
        .find(|m| m.role == RoleKind::Assistant)
        .cloned()
        .expect("assistant message");
    assert!(msg.text.starts_with("partial answer"), "{}", msg.text);
    assert!(msg.text.contains("/retry"));
    assert!(msg.error);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_marks_a_prompt_without_reply_as_interrupted() {
    let (mut state, dir) = fresh_state("r7-repair");
    let data = dir.join("data");
    state.new_session();
    if let Some(session) = state.active_session_mut() {
        session.messages.push(Msg::user("SLOW quitmid"));
        session.messages.push(Msg::assistant(""));
    }
    state.save_now();
    state.flush_saves();
    let reopened = State::new_with_data_dir(data);
    let last = reopened
        .sessions
        .iter()
        .find_map(|s| s.messages.last().filter(|m| m.role == RoleKind::Assistant))
        .cloned()
        .expect("assistant row");
    assert!(last.error);
    assert!(last.text.contains("/retry"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn file_operations_stay_inside_the_workspace() {
    let (mut state, dir) = fresh_state("r7-fileops");
    let ws = dir.join("workspace");
    state.handle_command("/newfile notes/a.txt");
    settle(&mut state);
    assert!(ws.join("notes/a.txt").is_file());
    state.handle_command("/newfile notes/a.txt");
    settle(&mut state);
    assert!(state.status.contains("already exists"), "{}", state.status);
    state.handle_command("/mv notes/a.txt notes/b.txt");
    settle(&mut state);
    assert!(ws.join("notes/b.txt").is_file() && !ws.join("notes/a.txt").exists());
    state.run_menu_action(MenuAction::DuplicateFile("notes/b.txt".into()));
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io()
    }));
    assert!(ws.join("notes/b copy.txt").is_file());
    state.handle_command("/rm notes");
    settle(&mut state);
    assert!(ws.join("notes").is_dir(), "non-empty folder needs -r");
    state.handle_command("/rm -r notes");
    settle(&mut state);
    assert!(!ws.join("notes").exists());
    state.handle_command("/rm ../outside");
    settle(&mut state);
    assert!(
        state.status.contains("inside the workspace"),
        "{}",
        state.status
    );
    state.handle_command("/mv a /etc/x");
    settle(&mut state);
    assert!(
        state.status.contains("inside the workspace"),
        "{}",
        state.status
    );
    state.run_menu_action(MenuAction::DeletePath {
        path: "x.txt".into(),
        is_dir: false,
    });
    assert_eq!(state.draft, "/rm x.txt");
    let _ = fs::remove_dir_all(&dir);
}

