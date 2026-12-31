//! Turns in a chat: errors, running replies and what an idle tick costs.

use super::support::fresh_state;
use super::support::streaming_state;
use super::support::*;
use crate::JumpFilter;
use crate::State;
use crate::model::Msg;
use crate::*;
use lumen_provider::ChatEvent;
use std::fs;
use std::sync::Arc;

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
    assert!(msg.text.contains("service is overloaded"), "{}", msg.text);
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
fn a_new_session_does_not_stop_the_running_turn() {
    let (mut state, _dir, _) = chat_state("keep-running");
    let running = active_id(&state);
    state.simulate_turn(Some((state.active_index(), 0)));
    state.new_session();
    assert!(state.busy());
    assert!(!state.turn_is_here());
    state.handle_key(lumen_input::KeyInput::Escape);
    assert!(state.busy(), "Escape in another chat does not stop it");
    let slot = state.streaming().expect("slot");
    assert_eq!(state.chats.sessions[slot.0].id, running);
    state.delete_current_now(false);
    assert!(state.busy(), "deleting another chat leaves the turn alone");
}

#[test]
fn a_running_turn_is_reported_in_its_own_folder_and_session() {
    let (mut state, dir, _) = chat_state("attribution");
    let first = state.ws.cwd.clone();
    let session = active_id(&state);
    state.simulate_turn(Some((state.active_index(), 0)));
    let other = dir.join("other");
    fs::create_dir_all(&other).expect("folder");
    state.set_workspace(&other);
    state.new_session();
    let (running, run) = state.chat.turn.running().next().expect("running");
    assert_eq!(run.cwd, first);
    assert_eq!(running, session);
}

#[test]
fn the_prompt_outline_lists_user_turns_and_jumps_to_one() {
    let (mut state, _dir) = fresh_state("prompt-outline");
    state.new_session();
    if let Some(session) = state.active_session_mut() {
        session.messages = vec![
            Msg::user("first question\nmore detail"),
            Msg::assistant("answer"),
            Msg::user("second question"),
            Msg::assistant("answer"),
        ];
    }
    state.open_prompt_outline();
    assert_eq!(state.jump_filter(), JumpFilter::Prompts);
    let labels: Vec<&str> = state
        .picker()
        .jump_results
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(labels, ["first question", "second question"]);
    assert_eq!(state.picker().index, 1);
    state.picker_pick(0);
    let id = state.active_session_id();
    assert_eq!(state.take_chat_reveal(&id), Some((0, 0)));

    state.set_picker(PickerKind::Jump);
    assert!(
        state
            .picker()
            .jump_results
            .iter()
            .all(|entry| entry.kind() != JumpKind::Prompt)
    );
}

/// Idle ticks must be near-free: no transcript work. Checked by what an idle tick does (it serialises
/// and writes nothing, and asks for no save), not by how long it takes: the latter fails on a busy box.
/// `bench_idle_tick` in `bench.rs` is the timing probe.
#[test]
fn idle_tick_does_no_transcript_work_with_a_large_transcript() {
    let (mut state, dir) = big_state("idle-tick", 30, 200, 1500);
    state.save();
    let stats = &state.store.save_stats;
    let before = (
        stats.requests.get(),
        stats.session_serializations.get(),
        stats.main_writes.get(),
        stats.log_appends.get(),
    );
    for _ in 0..500 {
        state.tick();
    }
    let stats = &state.store.save_stats;
    let after = (
        stats.requests.get(),
        stats.session_serializations.get(),
        stats.main_writes.get(),
        stats.log_appends.get(),
    );
    assert_eq!(before, after, "an idle tick touched the store");
    assert!(!state.save_pending());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn markdown_cache_is_bounded_by_bytes_not_only_by_entries() {
    let (state, _dir) = fresh_state("md-cache-bytes");
    // A streaming reply re-parses a longer text every frame: every version is a new entry.
    let paragraph = "word ".repeat(40);
    let mut text = String::new();
    let mut peak = 0usize;
    for _ in 0..400 {
        text.push_str(&paragraph);
        text.push_str("\n\n");
        let blocks = state.markdown_blocks(&text);
        assert!(!blocks.is_empty());
        peak = peak.max(state.transcript.markdown_cache.borrow().cached_bytes());
    }
    assert!(
        peak <= chat::MARKDOWN_CACHE_BYTES + text.len(),
        "cache held {peak} bytes of text"
    );
    // Still a cache: asking again for the same text is a hit.
    let first = state.markdown_blocks(&text);
    let second = state.markdown_blocks(&text);
    assert!(Arc::ptr_eq(&first, &second));
}
