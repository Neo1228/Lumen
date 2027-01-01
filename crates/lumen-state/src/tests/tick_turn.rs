//! Characterisation of how `State::tick` drains a turn's provider events. The expected values are
//! what the one-piece `tick` produced before it was split into per-concern polls.

use super::support::streaming_state;
use std::sync::Arc;
use std::time::Duration;

use lumen_core::session::ToolStatus;
use lumen_provider::{ChatEvent, ToolActivity};

use super::support::*;
use crate::model::Msg;
use crate::turn_machine::{PhaseKind, STOP_GRACE};
use crate::*;

fn last_msg(state: &State) -> Msg {
    state
        .active_session()
        .and_then(|session| session.messages.last().cloned())
        .expect("last message")
}

fn tool(name: &str, detail: &str, status: ToolStatus) -> ChatEvent {
    ChatEvent::Tool(ToolActivity {
        id: String::new(),
        parent: String::new(),
        name: name.into(),
        detail: detail.into(),
        status,
        result: String::new(),
    })
}

#[test]
fn deltas_accumulate_across_ticks_and_set_streaming_status() {
    let (mut state, _dir, tx) = streaming_state("tt-delta");
    let _ = tx.send(ChatEvent::Delta("Hel".into()));
    let _ = tx.send(ChatEvent::Delta("lo".into()));
    state.tick();
    assert_eq!(last_msg(&state).text, "Hello");
    assert_eq!(state.status, "Streaming…");
    let _ = tx.send(ChatEvent::Delta(" world".into()));
    state.tick();
    assert_eq!(last_msg(&state).text, "Hello world");
}

#[test]
fn tool_events_update_in_place_and_only_finished_writes_ask_for_diagnostics() {
    let cases = [
        ("read_file", ToolStatus::Done, false),
        ("write_file", ToolStatus::Running, false),
        ("write_file", ToolStatus::Done, true),
        ("replace_in_file", ToolStatus::Done, true),
        ("Edit", ToolStatus::Done, true),
        ("file_change", ToolStatus::Done, true),
    ];
    for (name, status, expect) in cases {
        let (mut state, _dir, tx) = streaming_state("tt-tool-diag");
        let _ = tx.send(tool(name, "src/a.rs", status));
        state.tick();
        // The flag is consumed by the same tick: a started run is the observable effect.
        assert_eq!(
            state.code.diag.running || state.code.diag.completed,
            expect,
            "{name} {status:?}"
        );
    }
    let (mut state, _dir, tx) = streaming_state("tt-tool-merge");
    let _ = tx.send(tool("shell", "ls", ToolStatus::Running));
    let _ = tx.send(tool("shell", "ls", ToolStatus::Done));
    let _ = tx.send(tool("shell", "pwd", ToolStatus::Running));
    state.tick();
    let tools = last_msg(&state).tools;
    assert_eq!(
        tools.len(),
        2,
        "same name+detail merges, new detail appends"
    );
    assert_eq!(tools[0].status, ToolStatus::Done.to_string());
    assert_eq!(tools[1].status, ToolStatus::Running.to_string());
}

#[test]
fn usage_events_sum_into_the_message_and_the_session_totals() {
    let (mut state, _dir, tx) = streaming_state("tt-usage");
    let before = (state.chats.total_tokens, state.chats.total_cost);
    let _ = tx.send(ChatEvent::Usage {
        input_tokens: 10,
        output_tokens: 5,
        cached_input_tokens: 0,
        cost_usd: 0.25,
    });
    let _ = tx.send(ChatEvent::Usage {
        input_tokens: 1,
        output_tokens: 2,
        cached_input_tokens: 0,
        cost_usd: 0.5,
    });
    state.tick();
    assert_eq!(state.chats.total_tokens, before.0 + 18);
    assert!((state.chats.total_cost - (before.1 + 0.75)).abs() < 1e-9);
    let msg = last_msg(&state);
    assert_eq!(msg.tokens, 18);
    assert!((msg.cost_usd - 0.75).abs() < 1e-9);
}

#[test]
fn done_fills_an_empty_reply_and_ends_the_turn() {
    let (mut state, _dir, tx) = streaming_state("tt-done-empty");
    let _ = tx.send(ChatEvent::Done {
        text: "final answer".into(),
    });
    assert!(state.tick());
    let msg = last_msg(&state);
    assert_eq!(msg.text, "final answer");
    assert!(!msg.error);
    assert!(msg.thought_secs.is_some());
    assert_eq!(state.status, "Ready");
    assert_no_turn_left(&state, "done");
}

#[test]
fn a_running_turn_reports_its_step_and_a_finished_one_keeps_its_duration() {
    let (mut state, _dir, tx) = streaming_state("tt-worked");
    let _ = tx.send(tool("run_command", "cargo test", ToolStatus::Running));
    state.tick();
    let (_, step) = state.turn_activity().expect("running turn");
    assert_eq!(
        step,
        Some(("run_command".to_owned(), "cargo test".to_owned()))
    );
    let _ = tx.send(tool("run_command", "cargo test", ToolStatus::Done));
    let _ = tx.send(ChatEvent::Done { text: "ok".into() });
    state.tick();
    assert!(state.turn_activity().is_none());
    assert!(last_msg(&state).worked_secs.is_some());
}

#[test]
fn done_keeps_streamed_text_and_ignores_later_events() {
    let (mut state, _dir, tx) = streaming_state("tt-done-keep");
    let _ = tx.send(ChatEvent::Delta("streamed".into()));
    let _ = tx.send(ChatEvent::Done {
        text: "replacement".into(),
    });
    let _ = tx.send(ChatEvent::Delta("late".into()));
    state.tick();
    assert_eq!(last_msg(&state).text, "streamed");
    assert_eq!(
        state.turn_kind(),
        PhaseKind::Idle,
        "the receiver is dropped after Done"
    );
}

#[test]
fn error_appends_the_friendly_cause_below_partial_text() {
    let (mut state, _dir, tx) = streaming_state("tt-error-partial");
    let _ = tx.send(ChatEvent::Delta("partial".into()));
    let _ = tx.send(ChatEvent::Error("HTTP 429: slow down".into()));
    state.tick();
    let msg = last_msg(&state);
    assert!(msg.error);
    assert!(msg.text.starts_with("partial\n\n"), "{}", msg.text);
    assert!(msg.text.contains("rate-limited"), "{}", msg.text);
    assert_eq!(state.status, "Error: HTTP 429: slow down");
    assert_eq!(state.turn_kind(), PhaseKind::Failed);
    assert_eq!(state.turn_failure(), Some("HTTP 429: slow down"));
    assert_no_turn_left(&state, "error");
}

#[test]
fn a_dropped_provider_channel_ends_the_turn_as_an_error() {
    let (mut state, _dir, tx) = streaming_state("tt-disconnect");
    drop(tx);
    assert!(state.tick());
    let msg = last_msg(&state);
    assert!(msg.error);
    assert_no_turn_left(&state, "disconnect");
    assert!(
        state
            .status
            .starts_with("Error: Provider ended without a response")
    );
}

/// Whatever way a turn ends, nothing of it is left: no busy flag, streaming slot, workspace or
/// start time (one phase owns them all, so they cannot be cleared one by one).
fn assert_no_turn_left(state: &State, how: &str) {
    assert!(!state.busy(), "{how}: busy");
    assert!(state.streaming().is_none(), "{how}: streaming");
    assert!(
        state.chat.turn.running().next().is_none(),
        "{how}: a running turn is left"
    );
}

#[test]
fn stop_cancels_at_once_and_the_turn_settles_when_the_provider_ends() {
    let (mut state, _dir, tx) = streaming_state("tt-end-stop");
    // The grace period runs on the state clock: stopped, a busy machine cannot outlast it.
    state.store.clock.freeze();
    let cancel = state.turn_cancel_flag();
    state.stop();
    assert!(
        cancel.load(std::sync::atomic::Ordering::SeqCst),
        "the provider is told to stop"
    );
    assert_eq!(state.turn_kind(), PhaseKind::Stopping);
    assert_no_turn_left(&state, "stop");
    assert_eq!(last_msg(&state).text, "_Stopped_");
    // A new prompt waits while the provider winds down, and says why.
    state.composer.draft = "next question".into();
    state.submit();
    assert_eq!(state.status, "Stopping the previous turn…");
    assert_eq!(state.composer.draft, "next question", "the draft is kept");
    // Late events from the stopped turn change nothing.
    let _ = tx.send(ChatEvent::Delta("late".into()));
    state.tick();
    assert_eq!(last_msg(&state).text, "_Stopped_");
    assert_eq!(state.turn_kind(), PhaseKind::Stopping);
    // The provider ends: the machine is idle and the app takes the next prompt.
    let _ = tx.send(ChatEvent::Done {
        text: String::new(),
    });
    state.tick();
    assert_eq!(state.turn_kind(), PhaseKind::Idle);
}

#[test]
fn what_a_stopped_turn_still_reports_is_kept_and_checkpointed_when_it_ends() {
    let (mut state, dir, tx) = streaming_state("tt-late");
    let session = state.active_session().map(|s| s.id.clone()).unwrap();
    let message = last_msg_index(&state);
    state.stop();
    // The command the person stopped is only now being killed.
    std::fs::write(dir.join("made.txt"), "partial").unwrap();
    let _ = tx.send(ChatEvent::FileChange(lumen_provider::FileChange {
        path: "made.txt".into(),
        before: lumen_provider::FileContent::Absent,
        after: lumen_provider::FileContent::Bytes(b"partial".to_vec()),
        added: 1,
        removed: 0,
        executable: false,
    }));
    let _ = tx.send(ChatEvent::Usage {
        input_tokens: 30,
        output_tokens: 4,
        cached_input_tokens: 0,
        cost_usd: 0.0,
    });
    state.tick();
    assert_eq!(state.turn_kind(), PhaseKind::Stopping);
    assert!(state.turn_checkpoint(&session, message).is_none());
    assert_eq!(last_msg(&state).tokens, 34);
    let _ = tx.send(ChatEvent::Done {
        text: String::new(),
    });
    state.tick();
    let turn = state
        .turn_checkpoint(&session, message)
        .expect("checkpoint");
    assert_eq!(turn.files[0].path, "made.txt");
    assert_eq!(last_msg(&state).text, "_Stopped_");
}

fn last_msg_index(state: &State) -> usize {
    state
        .active_session()
        .map_or(0, |session| session.messages.len().saturating_sub(1))
}

#[test]
fn a_provider_that_ignores_the_cancel_is_given_up_on_after_the_grace_period() {
    let (mut state, _dir, _tx) = streaming_state("tt-grace");
    state.store.clock.freeze();
    state.stop();
    assert_eq!(state.turn_kind(), PhaseKind::Stopping);
    state.tick();
    assert_eq!(
        state.turn_kind(),
        PhaseKind::Stopping,
        "inside the grace period it waits"
    );
    state
        .store
        .clock
        .advance(STOP_GRACE + Duration::from_millis(50));
    assert!(state.tick());
    assert_eq!(state.turn_kind(), PhaseKind::Idle);
}

#[test]
fn a_pending_approval_parks_the_turn_and_answering_it_resumes() {
    let (mut state, _dir, _tx) = streaming_state("tt-approval");
    state.set_approval_mode(ApprovalMode::Ask);
    let gate = Arc::clone(&state.chat.approval.gate);
    let owner = state.turn_owner();
    let waiter = std::thread::spawn(move || {
        gate.request(
            owner,
            lumen_provider::ApprovalRequest {
                tool: "run_command".into(),
                detail: "ls".into(),
                preview: None,
                kind: Default::default(),
                always_label: None,
                context: Default::default(),
            },
        )
    });
    assert!(wait_until(|| state.chat.approval.gate.pending_count() == 1));
    state.tick();
    assert_eq!(state.turn_kind(), PhaseKind::AwaitingApproval);
    assert!(state.busy(), "a parked turn still blocks a new one");
    let id = state.pending_approvals()[0].id;
    state.decide_approval(id, lumen_provider::ApprovalDecision::Approve);
    state.tick();
    assert_eq!(state.turn_kind(), PhaseKind::Streaming);
    assert_eq!(
        waiter.join().unwrap(),
        lumen_provider::ApprovalDecision::Approve
    );
}
