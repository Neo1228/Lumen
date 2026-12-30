//! Cold transcripts (a long idle session leaves memory, the store keeps it) and the workspace
//! extensions read that runs off the UI thread.

use std::fs;
use std::path::Path;

use super::support::*;
use crate::model::{Msg, Session};
use crate::persist::read_persisted;
use crate::*;

/// A message of roughly `size` bytes, different for every `n`.
fn message(n: usize, size: usize) -> Msg {
    let mut text = format!("message {n}: ");
    while text.len() < size {
        text.push_str("lorem ipsum dolor sit amet, consectetur adipiscing elit ");
    }
    text.truncate(size);
    if n.is_multiple_of(2) {
        Msg::user(text)
    } else {
        Msg::assistant(text)
    }
}

/// A long session that is not the active one and was last touched long ago.
fn add_long_session(state: &mut State, messages: usize, size: usize) -> String {
    let session = Session {
        extra: Default::default(),
        id: "long-1".into(),
        parent_id: None,
        title: "Long session".into(),
        badge: "L".into(),
        badge_color: 1,
        messages: (0..messages).map(|n| message(n, size)).collect(),
        updated: 1_000,
        unread: false,
    };
    state.chats.sessions.push(session);
    state.save();
    "long-1".into()
}

fn long_index(state: &State, id: &str) -> usize {
    state
        .chats
        .sessions
        .iter()
        .position(|session| session.id == id)
        .unwrap_or(usize::MAX)
}

fn stored_messages(dir: &Path, id: &str) -> usize {
    read_persisted(&dir.join("data/sessions.json"))
        .and_then(|store| store.sessions.into_iter().find(|s| s.id == id))
        .map_or(0, |session| session.messages.len())
}

fn texts(state: &State, id: &str) -> Vec<String> {
    state
        .chats
        .sessions
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.messages.iter().map(|m| m.text.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn a_cold_session_still_counts_toward_usage_and_its_spend_limit() {
    let (mut state, _dir) = fresh_state("cold-usage");
    let id = add_long_session(&mut state, 60, 300);
    let index = long_index(&state, &id);
    let reply = &mut state.chats.sessions[index].messages[1];
    reply.tokens = 100;
    reply.cost_usd = 2.0;
    reply.usage_detail = Some(Box::default());
    state.save();
    let before = state.all_chats_usage();
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    assert_eq!(state.all_chats_usage(), before);
    assert!((before.cost_usd - 2.0).abs() < 1e-9);
    state.set_session_spend_limit(100);
    assert!(state.spend_hold(long_index(&state, &id)));
}

#[test]
fn a_cold_session_leaves_memory_but_never_the_store() {
    let (mut state, dir) = fresh_state("cold-store");
    let id = add_long_session(&mut state, 60, 300);
    let before = texts(&state, &id);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    let index = long_index(&state, &id);
    assert!(
        state.chats.sessions[index].messages.is_empty(),
        "stub is empty"
    );
    assert!(state.is_cold(&id));
    assert_eq!(state.cold_message_count(&id), Some(60));
    assert!(
        state
            .cold_preview(&id)
            .is_some_and(|text| text.starts_with("message 59")),
        "preview"
    );
    // Saves keep writing the whole transcript.
    state.chats.sessions[0].title = "Renamed active".into();
    state.save();
    assert_eq!(stored_messages(&dir, &id), 60);
    assert!(state.is_cold(&id), "a save does not wake a cold session");
    // Restart: the store loads it whole.
    let reloaded = State::new_with_data_dir(dir.join("data"));
    assert_eq!(texts(&reloaded, &id), before);
    // Selecting loads it back in memory, equal to what left.
    state.select_session(index);
    assert!(!state.is_cold(&id));
    assert_eq!(texts(&state, &id), before);
    state.save();
    assert_eq!(stored_messages(&dir, &id), 60);
}

#[test]
fn a_touched_cold_session_loads_back_before_it_is_saved() {
    let (mut state, dir) = fresh_state("cold-touch");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    let index = long_index(&state, &id);
    // A background result lands on the stub: the new message follows the loaded ones.
    state.chats.sessions[index]
        .messages
        .push(Msg::system("late note"));
    state.save();
    assert!(!state.is_cold(&id));
    let all = texts(&state, &id);
    assert_eq!(all.len(), 61);
    assert_eq!(all.last().map(String::as_str), Some("late note"));
    assert!(all[0].starts_with("message 0"));
    assert_eq!(stored_messages(&dir, &id), 61);
    // A rename (metadata only) also loads it back instead of saving a stub.
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    state.chats.sessions[index].title = "Renamed".into();
    state.save();
    assert_eq!(stored_messages(&dir, &id), 61);
}

#[test]
fn a_missing_spill_file_is_rebuilt_from_the_store() {
    let (mut state, dir) = fresh_state("cold-missing");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    let _ = fs::remove_dir_all(dir.join("data/transcripts"));
    state.save();
    assert!(!state.is_cold(&id), "hydrated from the store");
    assert_eq!(texts(&state, &id).len(), 60);
    assert_eq!(stored_messages(&dir, &id), 60);
}

#[test]
fn another_window_writing_the_store_never_loses_a_cold_transcript() {
    let (mut state, dir) = fresh_state("cold-external");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    {
        let mut other = State::new_with_data_dir(dir.join("data"));
        other.new_session();
        other.chats.sessions[0].title = "From another window".into();
        other.save();
    }
    state.chats.sessions[0].title = "Mine".into();
    state.save();
    assert_eq!(stored_messages(&dir, &id), 60, "transcript intact");
    assert!(
        state
            .chats
            .sessions
            .iter()
            .any(|s| s.title == "From another window"),
        "the other window's session merged"
    );
    assert!(state.is_cold(&id), "a foreign change left it cold");
    assert_eq!(state.cold_message_count(&id), Some(60));
    state.select_session(long_index(&state, &id));
    assert_eq!(texts(&state, &id).len(), 60);
}

#[test]
fn an_external_edit_to_a_cold_transcript_loads_the_newer_copy() {
    let (mut state, dir) = fresh_state("cold-external-edit");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    {
        let mut other = State::new_with_data_dir(dir.join("data"));
        let index = long_index(&other, &id);
        other.chats.sessions[index]
            .messages
            .push(Msg::user("written elsewhere"));
        other.save();
    }
    state.save();
    assert!(!state.is_cold(&id), "a changed disk copy is merged");
    let all = texts(&state, &id);
    assert_eq!(all.len(), 61);
    assert_eq!(all.last().map(String::as_str), Some("written elsewhere"));
    assert_eq!(stored_messages(&dir, &id), 61);
}

#[test]
fn an_external_delete_of_a_cold_transcript_removes_it_without_loading() {
    let (mut state, dir) = fresh_state("cold-external-delete");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    {
        let mut other = State::new_with_data_dir(dir.join("data"));
        let index = long_index(&other, &id);
        other.chats.sessions.remove(index);
        other.save();
    }
    state.save();
    assert!(!state.is_cold(&id));
    assert_eq!(long_index(&state, &id), usize::MAX);
    assert_eq!(stored_messages(&dir, &id), 0);
}

#[test]
fn deleting_a_cold_session_removes_its_spill_file() {
    let (mut state, dir) = fresh_state("cold-delete");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    let spills = |dir: &Path| -> usize {
        fs::read_dir(dir.join("data/transcripts"))
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|pid| fs::read_dir(pid.path()).into_iter().flatten().flatten())
            .count()
    };
    assert_eq!(spills(&dir), 1);
    let index = long_index(&state, &id);
    state.chats.sessions.remove(index);
    state.save();
    assert_eq!(spills(&dir), 0);
    assert_eq!(stored_messages(&dir, &id), 0);
}

#[test]
fn a_few_huge_messages_go_cold_by_size_not_count() {
    let (mut state, _dir) = fresh_state("cold-bytes");
    // 10 messages of 1 MiB: far below the message-count threshold, above the byte threshold.
    let id = add_long_session(&mut state, 10, 1024 * 1024);
    assert_eq!(state.evict_cold_transcripts(2_000, 60), 1);
    assert!(state.is_cold(&id));
    assert!(
        state.chats.sessions[long_index(&state, &id)]
            .messages
            .is_empty()
    );
}

// ---- the workspace extensions read ----

// ---- the draft autosave ----

#[test]
fn the_background_pass_writes_off_thread_then_drops_the_messages() {
    let (mut state, _dir) = fresh_state("cold-async");
    let id = add_long_session(&mut state, 60, 100);
    state.start_eviction(50, 60);
    assert!(
        !state.is_cold(&id),
        "messages stay until the file is written"
    );
    let started = Instant::now();
    while state.finish_eviction() {
        assert!(
            started.elapsed().as_secs() < 10,
            "spill write never finished"
        );
        std::thread::yield_now();
    }
    assert!(state.is_cold(&id));
    assert_eq!(state.cold_message_count(&id), Some(60));
}
