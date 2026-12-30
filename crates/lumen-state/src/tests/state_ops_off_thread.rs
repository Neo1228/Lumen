//! File operations, plugin changes and saves that used to touch the disk on the UI thread: the
//! command returns with the work still pending (`Working…` in the status line), and the outcome
//! lands on tick.

use std::fs;
use std::time::Duration;

use super::support::*;
use crate::model::{Msg, Session};
use crate::*;

#[test]
fn a_failed_operation_says_so_and_changes_nothing() {
    let (mut state, _dir) = fresh_state("ops-fail");
    fs::write(state.ws.cwd.join("taken"), "x").unwrap();
    state.handle_command("/newfile taken");
    settle(&mut state);
    assert_eq!(state.status, "taken already exists");
    assert_eq!(fs::read_to_string(state.ws.cwd.join("taken")).unwrap(), "x");
    state.handle_command("/mv missing elsewhere");
    settle(&mut state);
    assert_eq!(state.status, "missing does not exist");
    state.handle_command("/rm nothing-here");
    settle(&mut state);
    assert_eq!(state.status, "nothing-here does not exist");
    assert!(!state.ws.cwd.join("elsewhere").exists());
}

#[test]
fn a_result_for_a_workspace_left_behind_does_not_touch_the_new_one() {
    let (mut state, dir) = fresh_state("ops-moved");
    let other = dir.join("other");
    fs::create_dir_all(&other).unwrap();
    settle(&mut state);
    let first = state.ws.cwd.clone();
    state.handle_command("/newfile late.txt");
    state.set_workspace(&other);
    settle(&mut state);
    assert!(
        first.join("late.txt").is_file(),
        "the file was made where it was asked"
    );
    assert!(!other.join("late.txt").exists());
    assert!(
        state.preview.viewer.is_none(),
        "the new workspace's viewer is untouched"
    );
    assert!(
        state.status.contains("previous workspace"),
        "honest about where it landed: {}",
        state.status
    );
}

// ---- the store streamed instead of built as one string ----

fn desktop(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    state.store.save_debounce = Duration::from_millis(1);
    (state, dir)
}

fn cold_session_state(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = desktop(tag);
    state.chats.sessions.push(Session {
        extra: Default::default(),
        id: "long-1".into(),
        parent_id: None,
        title: "Long".into(),
        badge: "L".into(),
        badge_color: 1,
        messages: (0..80)
            .map(|n| Msg::user(format!("message {n} \"q\"\nx")))
            .collect(),
        updated: 1_000,
        unread: false,
    });
    state.save();
    settle_save(&mut state);
    assert_eq!(
        state.evict_cold_transcripts(50, 60),
        1,
        "the long session went cold"
    );
    (state, dir)
}

fn settle_save(state: &mut State) {
    assert!(wait_until(|| {
        state.tick();
        *state.save_status() == SaveStatus::Idle && !state.save_pending()
    }));
}

fn message_count(state: &State, id: &str) -> usize {
    state
        .chats
        .sessions
        .iter()
        .find(|s| s.id == id)
        .map_or(0, |s| s.messages.len())
}

#[test]
fn the_writer_thread_streams_a_cold_session_from_its_spill_file() {
    let (mut state, dir) = cold_session_state("stream-cold");
    state.chats.sessions[0].title = "renamed".into();
    state.save();
    settle_save(&mut state);
    assert!(state.is_cold("long-1"), "saving does not wake it");
    let reloaded = reload(&dir);
    assert_eq!(message_count(&reloaded, "long-1"), 80);
    assert_eq!(reloaded.chats.sessions[0].title, "renamed");
}

#[test]
fn a_store_written_by_streaming_equals_the_one_whole_value_encoding() {
    let (mut state, dir) = cold_session_state("stream-equal");
    state.save();
    settle_save(&mut state);
    let streamed = fs::read_to_string(dir.join("data/sessions.json")).unwrap();
    // The same state encoded as one value, the way the store was written before it streamed.
    state.hydrate_all_cold();
    let blobs = state
        .chats
        .sessions
        .iter()
        .map(|s| serde_json::to_string(s).unwrap())
        .collect::<Vec<_>>()
        .join(",");
    let array = serde_json::value::RawValue::from_string(format!("[{blobs}]")).unwrap();
    let whole = serde_json::to_string_pretty(&state.store_view(&*array)).unwrap();
    assert_eq!(streamed, whole);
}

#[test]
fn the_log_checkpoint_streamed_with_a_cold_session_recovers_the_whole_session() {
    let (state, dir) = cold_session_state("stream-log");
    drop(state);
    // Lose the store: the recovery log alone must bring the long session back.
    let store = dir.join("data/sessions.json");
    fs::write(&store, "{ not json").unwrap();
    let recovered = reload(&dir);
    assert_eq!(message_count(&recovered, "long-1"), 80);
}

#[test]
fn a_spill_file_that_changed_length_stops_the_save_and_leaves_the_store_alone() {
    let (mut state, dir) = cold_session_state("stream-torn");
    let spill = state
        .store
        .sessions_cache
        .borrow()
        .spill_of("long-1")
        .map(|spill| spill.path.clone())
        .unwrap();
    // Not a missing file (that one is rebuilt from the store): a file that is there but cut short.
    let mut text = fs::read(&spill).unwrap();
    text.truncate(text.len() / 2);
    fs::write(&spill, text).unwrap();
    state.chats.sessions[0].title = "must not be saved without the transcript".into();
    state.save();
    settle_save(&mut state);
    assert_eq!(
        message_count(&state, "long-1"),
        80,
        "a cut-short spill is rebuilt from the store, never saved as it is"
    );
    let reloaded = reload(&dir);
    assert_eq!(
        message_count(&reloaded, "long-1"),
        80,
        "the transcript survived"
    );
}
