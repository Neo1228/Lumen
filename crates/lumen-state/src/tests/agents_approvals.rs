//! State tests: agents, approvals, events and turn hooks.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::Instant;

use super::support::*;
use crate::agents::*;
use crate::approvals::*;
use crate::*;
use lumen_provider::{ApprovalDecision, ApprovalRequest, ChatEvent};

#[test]
fn approval_gate_blocks_until_decision() {
    let gate = Arc::new(ApprovalGate::new());
    let worker_gate = Arc::clone(&gate);
    let handle = std::thread::spawn(move || {
        worker_gate.request(
            MAIN_TURN_OWNER,
            ApprovalRequest {
                tool: "run_command".into(),
                detail: "cargo test".into(),
                preview: None,
                kind: Default::default(),
                always_label: None,
                context: Default::default(),
            },
        )
    });
    wait_until(|| gate.pending_count() > 0);
    let pending = gate.pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].tool, "run_command");
    assert!(gate.decide(pending[0].id, ApprovalDecision::Approve));
    assert_eq!(
        handle.join().unwrap_or(ApprovalDecision::Deny),
        ApprovalDecision::Approve
    );
}

#[test]
fn cancelling_agent_denies_only_its_pending_approvals() {
    let (mut state, dir) = fresh_state("agent-approval");
    let gate = Arc::clone(&state.approval.gate);
    let agent_gate = Arc::clone(&gate);
    let agent = std::thread::spawn(move || {
        agent_gate.request(
            Owner::Agent(7),
            ApprovalRequest {
                tool: "run_command".into(),
                detail: "cargo test".into(),
                preview: None,
                kind: Default::default(),
                always_label: None,
                context: Default::default(),
            },
        )
    });
    let main_gate = Arc::clone(&gate);
    let main = std::thread::spawn(move || {
        main_gate.request(
            MAIN_TURN_OWNER,
            ApprovalRequest {
                tool: "write_file".into(),
                detail: "a.txt".into(),
                preview: None,
                kind: Default::default(),
                always_label: None,
                context: Default::default(),
            },
        )
    });
    assert!(wait_until(|| gate.pending_count() == 2));
    state.agents.push(running_agent(7));
    assert!(state.cancel_agent(7));
    assert_eq!(
        agent.join().unwrap_or(ApprovalDecision::Approve),
        ApprovalDecision::Deny
    );
    let left = state.pending_approvals();
    assert_eq!(left.len(), 1, "main turn approval must survive: {left:?}");
    assert_eq!(left[0].owner, MAIN_TURN_OWNER);
    state.decide_approval(left[0].id, ApprovalDecision::Approve);
    assert_eq!(
        main.join().unwrap_or(ApprovalDecision::Deny),
        ApprovalDecision::Approve
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn agent_completion_routes_to_originating_session() {
    let dir = fresh_dir("agent-session-route");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let origin = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    state.new_session();
    let active = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    assert_ne!(origin, active);
    let (tx, rx) = mpsc::channel::<ChatEvent>();
    let id = 42u32;
    state.agents.push(AgentRun {
        id,
        role: AgentRole::Worker,
        title: "Background task".into(),
        prompt: "do work".into(),
        status: RunState::Running,
        detail: "Working".into(),
        output: String::new(),
        tokens: 0,
        cost_usd: 0.0,
        elapsed_secs: 0,
        rx: Some(rx),
        cancel: Arc::new(AtomicBool::new(false)),
        started: Instant::now(),
        finished_secs: None,
        writes_in: None,
    });
    state.agent_sessions.insert(id, origin.clone());
    let _ = tx.send(ChatEvent::Done {
        text: "finished".into(),
    });
    state.tick();
    assert!(
        state.inbox.iter().any(|entry| entry.session_id == origin),
        "inbox={:?}",
        state.inbox
    );
    assert!(
        state
            .sessions
            .iter()
            .find(|session| session.id == origin)
            .is_some_and(|session| session.unread),
        "origin session should be marked unread"
    );
    assert!(!state.agent_sessions.contains_key(&id));
    let _ = fs::remove_dir_all(&dir);
}
