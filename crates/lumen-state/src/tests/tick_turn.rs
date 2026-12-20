//! Characterisation of how `State::tick` drains a turn's provider events. The expected values are
//! what the one-piece `tick` produced before it was split into per-concern polls.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use lumen_core::session::ToolStatus;
use lumen_provider::{ChatEvent, ToolActivity};

use super::support::*;
use crate::approvals::MAIN_TURN_OWNER;
use crate::model::Msg;
use crate::turn_machine::{PhaseKind, STOP_GRACE};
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
        .and_then(|session| session.messages.last().cloned())
        .expect("last message")
}

fn tool(name: &str, detail: &str, status: ToolStatus) -> ChatEvent {
    ChatEvent::Tool(ToolActivity {
        name: name.into(),
        detail: detail.into(),
        status,
        result: String::new(),
    })
}

#[test]
fn quiet_channel_keeps_the_turn_running() {
    let (mut state, _dir, _tx) = streaming_state("tt-quiet");
    state.tick();
    assert!(state.busy());
    assert!(state.turn.slot().is_some());
    assert_eq!(
        state.turn.kind(),
        PhaseKind::Queued,
        "nothing has arrived yet"
    );
}

#[test]
fn status_event_replaces_the_status_line() {
    let (mut state, _dir, tx) = streaming_state("tt-status");
    let _ = tx.send(ChatEvent::Status("Reading files".into()));
    assert!(state.tick());
    assert_eq!(state.status, "Reading files");
    assert!(state.busy());
    assert_eq!(
        state.turn.kind(),
        PhaseKind::Streaming,
        "the first event starts streaming"
    );
}

#[test]
fn thoughts_join_with_newlines_and_stamp_the_thinking_time() {
    let (mut state, _dir, tx) = streaming_state("tt-thought");
    let _ = tx.send(ChatEvent::Thought("first".into()));
    let _ = tx.send(ChatEvent::Thought("second".into()));
    state.tick();
    let msg = last_msg(&state);
    assert_eq!(msg.thought, "first\nsecond");
    assert!(msg.thought_secs.is_some());
    assert_eq!(state.status, "Thinking…");
    let _ = tx.send(ChatEvent::Thought("third".into()));
    state.tick();
    assert_eq!(last_msg(&state).thought, "first\nsecond\nthird");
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
    ];
    for (name, status, expect) in cases {
        let (mut state, _dir, tx) = streaming_state("tt-tool-diag");
        let _ = tx.send(tool(name, "src/a.rs", status));
        state.tick();
        // The flag is consumed by the same tick: a started run is the observable effect.
        assert_eq!(
            state.diag.running || state.diag.completed,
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
    let before = (state.total_tokens, state.total_cost);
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
    assert_eq!(state.total_tokens, before.0 + 18);
    assert!((state.total_cost - (before.1 + 0.75)).abs() < 1e-9);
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
        state.turn.kind(),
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
    assert_eq!(state.turn.kind(), PhaseKind::Failed);
    assert_eq!(state.turn.failure(), Some("HTTP 429: slow down"));
    assert_no_turn_left(&state, "error");
}

#[test]
fn error_status_is_shortened_to_sixty_characters() {
    let (mut state, _dir, tx) = streaming_state("tt-error-long");
    let long = "x".repeat(200);
    let _ = tx.send(ChatEvent::Error(long));
    state.tick();
    assert!(state.status.starts_with("Error: xxx"));
    assert!(
        state.status.chars().count() <= "Error: ".len() + 61,
        "{}",
        state.status
    );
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

#[test]
fn finished_turn_with_pending_prompt_state_saves_once_and_clears_the_turn_cwd() {
    let (mut state, _dir, tx) = streaming_state("tt-cwd");
    assert!(
        state.turn.cwd().is_some(),
        "a running turn knows its workspace"
    );
    let _ = tx.send(ChatEvent::Done { text: "ok".into() });
    state.tick();
    assert!(state.turn.cwd().is_none());
}

#[test]
fn tooltip_appears_after_the_hover_delay_and_clears_with_the_hover() {
    let (mut state, _dir) = fresh_state("tt-tooltip");
    state.hovered = Some("btn".into());
    state.hover_since = Some(Instant::now());
    state.tick();
    assert!(!state.tooltip_shown, "not before the delay");
    state.hover_since =
        Instant::now().checked_sub(layout::TOOLTIP_DELAY + Duration::from_millis(50));
    assert!(state.tick());
    assert!(state.tooltip_shown);
    state.hovered = None;
    state.tick();
    assert!(!state.tooltip_shown);
}

#[test]
fn hook_failures_replace_the_status_line() {
    let (mut state, _dir) = fresh_state("tt-hook");
    let _ = state.approval.hook_tx.send("Hook failed: boom".into());
    assert!(state.tick());
    assert_eq!(state.status, "Hook failed: boom");
}

/// Whatever way a turn ends, nothing of it is left: no busy flag, streaming slot, workspace or
/// start time (one phase owns them all, so they cannot be cleared one by one).
fn assert_no_turn_left(state: &State, how: &str) {
    assert!(!state.busy(), "{how}: busy");
    assert!(state.turn.slot().is_none(), "{how}: streaming");
    assert!(
        state.turn.started().is_none() || state.turn.kind() == PhaseKind::Stopping,
        "{how}: started"
    );
    assert!(
        state.turn.cwd().is_none() || state.turn.kind() == PhaseKind::Stopping,
        "{how}: cwd"
    );
}

#[test]
fn every_way_a_turn_ends_clears_the_whole_turn() {
    let (mut state, _dir, tx) = streaming_state("tt-end-done");
    let _ = tx.send(ChatEvent::Done { text: "ok".into() });
    state.tick();
    assert_no_turn_left(&state, "done");
    assert_eq!(state.turn.kind(), PhaseKind::Idle);

    let (mut state, _dir, _tx) = streaming_state("tt-end-exit");
    state.interrupt_turn_for_exit();
    assert_no_turn_left(&state, "exit");
    assert_eq!(state.turn.kind(), PhaseKind::Idle);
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
    assert_eq!(state.turn.kind(), PhaseKind::Stopping);
    assert_no_turn_left(&state, "stop");
    assert_eq!(last_msg(&state).text, "_Stopped_");
    // A new prompt waits while the provider winds down, and says why.
    state.draft = "next question".into();
    state.submit();
    assert_eq!(state.status, "Stopping the previous turn…");
    assert_eq!(state.draft, "next question", "the draft is kept");
    // Late events from the stopped turn change nothing.
    let _ = tx.send(ChatEvent::Delta("late".into()));
    state.tick();
    assert_eq!(last_msg(&state).text, "_Stopped_");
    assert_eq!(state.turn.kind(), PhaseKind::Stopping);
    // The provider ends: the machine is idle and the app takes the next prompt.
    let _ = tx.send(ChatEvent::Done {
        text: String::new(),
    });
    state.tick();
    assert_eq!(state.turn.kind(), PhaseKind::Idle);
}

#[test]
fn a_provider_that_ignores_the_cancel_is_given_up_on_after_the_grace_period() {
    let (mut state, _dir, _tx) = streaming_state("tt-grace");
    state.store.clock.freeze();
    state.stop();
    assert_eq!(state.turn.kind(), PhaseKind::Stopping);
    state.tick();
    assert_eq!(
        state.turn.kind(),
        PhaseKind::Stopping,
        "inside the grace period it waits"
    );
    state
        .store
        .clock
        .advance(STOP_GRACE + Duration::from_millis(50));
    assert!(state.tick());
    assert_eq!(state.turn.kind(), PhaseKind::Idle);
}

#[test]
fn a_pending_approval_parks_the_turn_and_answering_it_resumes() {
    let (mut state, _dir, _tx) = streaming_state("tt-approval");
    state.set_approval_mode(ApprovalMode::Ask);
    let gate = Arc::clone(&state.approval.gate);
    let waiter = std::thread::spawn(move || {
        gate.request(
            MAIN_TURN_OWNER,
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
    assert!(wait_until(|| state.approval.gate.pending_count() == 1));
    state.tick();
    assert_eq!(state.turn.kind(), PhaseKind::AwaitingApproval);
    assert!(state.busy(), "a parked turn still blocks a new one");
    let id = state.pending_approvals()[0].id;
    state.decide_approval(id, lumen_provider::ApprovalDecision::Approve);
    state.tick();
    assert_eq!(state.turn.kind(), PhaseKind::Streaming);
    assert_eq!(
        waiter.join().unwrap(),
        lumen_provider::ApprovalDecision::Approve
    );
}
