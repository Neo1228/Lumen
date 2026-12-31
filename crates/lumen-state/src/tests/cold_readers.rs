//! Readers of a transcript that left memory, and deletion with undo.

use std::fs;

use super::support::*;
use crate::model::{Msg, Session};
use crate::persist::read_persisted;
use crate::*;

/// A long session that is not the active one, already moved out of memory.
fn cold_session(state: &mut State) -> String {
    let messages = (0..60)
        .map(|n| {
            let mut message = Msg::user(format!("message {n}"));
            if n == 7 {
                message.text = "the needle line".into();
                message.tokens = 5;
                message.error = true;
            }
            message
        })
        .collect();
    state.chats.sessions.push(Session {
        extra: Default::default(),
        id: "cold-1".into(),
        parent_id: None,
        title: "Long session".into(),
        badge: "L".into(),
        badge_color: 1,
        messages,
        updated: 1_000,
        unread: false,
    });
    state.save();
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    "cold-1".into()
}

fn index_of(state: &State, id: &str) -> usize {
    state
        .chats
        .sessions
        .iter()
        .position(|session| session.id == id)
        .unwrap_or(usize::MAX)
}

#[test]
fn undoing_the_delete_of_a_cold_session_brings_the_transcript_back() {
    let (mut state, dir) = fresh_state("cold-undo");
    let id = cold_session(&mut state);
    let index = index_of(&state, &id);
    state.delete_session_now(index, false);
    assert!(state.undo_session_delete());
    state.save();
    assert_eq!(
        state.chats.sessions[index_of(&state, &id)].messages.len(),
        60
    );
    let stored = read_persisted(&dir.join("data/sessions.json"))
        .and_then(|store| store.sessions.into_iter().find(|session| session.id == id))
        .map(|session| session.messages.len());
    assert_eq!(stored, Some(60));
}

#[test]
fn search_history_fork_export_and_ipc_read_a_cold_session() {
    let (mut state, dir) = fresh_state("cold-read");
    let id = cold_session(&mut state);

    state.chats.search = "needle".into();
    assert_eq!(state.filtered_sessions(), vec![index_of(&state, &id)]);
    state.chats.search.clear();

    state.history_set_query("needle");
    let rows = state.history_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].messages, rows[0].tokens, rows[0].errors),
        (60, 5, 1)
    );
    assert!(
        rows[0].preview.ends_with("message 59"),
        "{}",
        rows[0].preview
    );
    state.history_clear_query();

    let read = state.ipc_dispatch("sessions.read", &serde_json::json!({ "id": id }));
    let count = read
        .ok()
        .and_then(|value| value["messages"].as_array().map(Vec::len));
    assert_eq!(count, Some(20));

    assert!(state.history_export(&id));
    let path = dir.join("data/exports/long-session-transcript.md");
    wait_for(&mut state, |_| path.is_file());
    let exported = fs::read_to_string(&path).unwrap_or_default();
    assert!(exported.contains("the needle line"), "{exported}");
    assert!(state.is_cold(&id), "reading does not load it back");

    assert!(state.history_fork(&id).is_some());
    assert_eq!(state.chats.sessions[0].messages.len(), 60);
}

#[test]
fn images_of_cold_and_undoable_sessions_stay_referenced() {
    let (mut state, _dir) = fresh_state("cold-images");
    let mut message = Msg::user("look");
    message.images.push(lumen_core::session::MsgImage {
        name: "shot.png".into(),
        media_type: "image/png".into(),
        sha256: "abc123".into(),
        bytes: 3,
    });
    let id = cold_session(&mut state);
    let index = index_of(&state, &id);
    state.hydrate_session(&id);
    state.chats.sessions[index].messages.push(message);
    state.save();
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    assert!(state.referenced_images().contains("abc123"));
    state.delete_session_now(index, false);
    assert!(state.referenced_images().contains("abc123"));
}

#[test]
fn bulk_delete_leaves_selected_rows_the_filter_hides() {
    let (mut state, _dir) = fresh_state("history-hidden");
    let id = cold_session(&mut state);
    let other = state.chats.sessions[0].id.clone();
    state.history_toggle_select(&id);
    state.history_toggle_select(&other);
    state.history_set_query("needle");
    assert_eq!(state.history_selected_count(), 1);
    assert_eq!(state.history_delete_selected(), 1);
    assert_eq!(index_of(&state, &id), usize::MAX);
    assert_ne!(index_of(&state, &other), usize::MAX);
}
