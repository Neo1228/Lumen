//! State tests: agents, approvals, events and turn hooks.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use super::support::*;
use crate::agents::*;
use crate::approvals::*;
use crate::model::*;
use crate::types::*;
use crate::*;
use lumen_provider::{ApprovalDecision, ApprovalRequest, ChatEvent};

#[test]
fn done_event_is_not_overwritten_by_channel_close() {
    let dir = fresh_dir("done-close");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    let index = state.active_index();
    if let Some(session) = state.sessions.get_mut(index) {
        session.messages.push(Msg::assistant(""));
    }
    let msg_index = state
        .sessions
        .get(index)
        .map(|session| session.messages.len().saturating_sub(1))
        .unwrap_or(0);
    let (tx, rx) = mpsc::channel::<ChatEvent>();
    state.script_turn((index, msg_index), rx);
    let _ = tx.send(ChatEvent::Delta("OK".into()));
    let _ = tx.send(ChatEvent::Done { text: "OK".into() });
    drop(tx);
    state.tick();
    if let Some(msg) = state
        .sessions
        .get(index)
        .and_then(|session| session.messages.get(msg_index))
    {
        assert_eq!(msg.text, "OK");
        assert!(!msg.error, "done event should not be marked error");
    }
    assert_eq!(state.status, "Ready");
    assert!(!state.busy());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn inbox_attention_mute_and_hooks_work() {
    let dir = fresh_dir("inbox-hooks");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(workspace.join(".lumen"));
    #[cfg(unix)]
    let _ = fs::write(
        workspace.join(".lumen/hooks.json"),
        r#"{"on_turn_complete":["cat > hook_out.txt"]}"#,
    );
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    #[cfg(unix)]
    trust_workspace_hooks(&state, &workspace);
    state.new_session();
    state.handle_command("/rename Origin");
    let origin_id = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    state.new_session();
    state.handle_command("/rename Other");
    let origin_index = state
        .sessions
        .iter()
        .position(|session| session.id == origin_id)
        .unwrap_or(0);
    state.select_session(origin_index);
    state.select_session(usize::from(origin_index == 0));
    state.complete_attention(&origin_id, "Turn complete", "finished", "turn");
    assert_eq!(state.inbox.len(), 1);
    assert_eq!(state.unread_count(), 1);
    assert!(
        state
            .sessions
            .iter()
            .find(|session| session.id == origin_id)
            .is_some_and(|session| session.unread)
    );
    #[cfg(unix)]
    {
        let hook_path = workspace.join("hook_out.txt");
        let mut hook_out = String::new();
        wait_until(|| {
            hook_out = fs::read_to_string(&hook_path).unwrap_or_default();
            hook_out.contains("Turn complete")
        });
        assert!(hook_out.contains("Turn complete"), "hook_out={hook_out}");
        assert!(hook_out.contains("on_turn_complete") || hook_out.contains("turn"));
    }
    state.handle_command("/inbox");
    assert_eq!(state.center_tab(), CenterTab::Inbox);
    state.select_inbox_entry(0);
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert!(
        state
            .active_session()
            .is_some_and(|session| session.id == origin_id)
    );
    assert_eq!(state.unread_count(), 0);
    assert!(
        !state
            .sessions
            .iter()
            .find(|session| session.id == origin_id)
            .is_some_and(|session| session.unread)
    );
    state.complete_attention(&origin_id, "Agent done", "ok", "agent");
    assert_eq!(state.unread_count(), 1);
    state.toggle_inbox_unread(0);
    assert_eq!(state.unread_count(), 0);
    state.toggle_inbox_unread(0);
    state.handle_command("/inbox read");
    assert_eq!(state.unread_count(), 0);
    state.handle_command("/notify mute");
    assert!(state.is_workspace_muted(&workspace));
    state.handle_command("/notify unmute");
    assert!(!state.is_workspace_muted(&workspace));
    state.handle_command("/inbox clear");
    assert!(state.inbox.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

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
fn multi_agent_parsing_polling_and_cancel_work() {
    assert_eq!(
        parse_agent_command("scout check auth flow"),
        (AgentRole::Scout, "check auth flow".to_owned())
    );
    assert_eq!(
        parse_agent_command("review: inspect stream"),
        (AgentRole::Reviewer, "inspect stream".to_owned())
    );
    assert_eq!(
        parse_agent_command("fix flaky retry"),
        (AgentRole::Scout, "fix flaky retry".to_owned())
    );
    assert_eq!(
        parse_agent_command("scout"),
        (AgentRole::Scout, String::new())
    );
    let dir = fresh_dir("agents");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.join("data"));
    let (tx, rx) = mpsc::channel::<ChatEvent>();
    state.agents.push(AgentRun {
        id: 7,
        role: AgentRole::Tester,
        title: "Run focused checks".into(),
        prompt: "Run focused checks".into(),
        status: RunState::Running,
        detail: "Starting…".into(),
        output: String::new(),
        tokens: 0,
        cost_usd: 0.0,
        elapsed_secs: 0,
        rx: Some(rx),
        cancel: Arc::new(AtomicBool::new(false)),
        started: Instant::now(),
        finished_secs: None,
    });
    state.selected_agent = Some(7);
    let _ = tx.send(ChatEvent::Thought("thinking".into()));
    let _ = tx.send(ChatEvent::Delta("found ".into()));
    let _ = tx.send(ChatEvent::Delta("issue".into()));
    let _ = tx.send(ChatEvent::Usage {
        input_tokens: 10,
        output_tokens: 5,
        cached_input_tokens: 4,
        cost_usd: 0.002,
    });
    assert!(state.tick());
    if let Some(run) = state.agents.first() {
        assert_eq!(run.output, "found issue");
        assert_eq!(run.tokens, 15);
        assert_eq!(run.status, RunState::Running);
    }
    let _ = tx.send(ChatEvent::Done {
        text: "final".into(),
    });
    assert!(state.tick());
    if let Some(run) = state.agents.first() {
        assert_eq!(run.status, RunState::Done);
        assert_eq!(run.output, "found issue");
        assert!(run.finished_secs.is_some());
    }
    assert_eq!(state.active_agents(), 0);
    let (tx2, rx2) = mpsc::channel::<ChatEvent>();
    state.agents.push(AgentRun {
        id: 8,
        role: AgentRole::Worker,
        title: "Edit file".into(),
        prompt: "Edit file".into(),
        status: RunState::Running,
        detail: "Working".into(),
        output: String::new(),
        tokens: 0,
        cost_usd: 0.0,
        elapsed_secs: 0,
        rx: Some(rx2),
        cancel: Arc::new(AtomicBool::new(false)),
        started: Instant::now(),
        finished_secs: None,
    });
    assert!(state.cancel_agent(8));
    if let Some(run) = state.agents.get(1) {
        assert_eq!(run.status, RunState::Cancelled);
    }
    drop(tx2);
    let _ = state.tick();
    assert!(!state.tick());
    state.handle_command("/agents clear");
    assert!(state.agents.is_empty() || state.agents.iter().all(|run| run.status.is_active()));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cancelling_agent_denies_only_its_pending_approvals() {
    let (mut state, dir) = fresh_state("agent-approval");
    let gate = Arc::clone(&state.approval.gate);
    let agent_gate = Arc::clone(&gate);
    let agent = std::thread::spawn(move || {
        agent_gate.request(
            7,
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
fn done_event_for_background_session_marks_it_unread() {
    let (mut state, dir) = fresh_state("stream-switch");
    state.new_session();
    let origin = state.active_index();
    let origin_id = state.sessions[origin].id.clone();
    state.sessions[origin].messages.push(Msg::user("q"));
    state.sessions[origin].messages.push(Msg::assistant(""));
    let (tx, rx) = mpsc::channel();
    state.script_turn((origin, 1), rx);
    state.select_session(origin + 1);
    let _ = tx.send(ChatEvent::Delta("answer".into()));
    let _ = tx.send(ChatEvent::Done {
        text: String::new(),
    });
    state.tick();
    let session = state.sessions.iter().find(|s| s.id == origin_id);
    assert_eq!(
        session
            .and_then(|s| s.messages.get(1))
            .map(|m| m.text.as_str()),
        Some("answer")
    );
    assert!(session.is_some_and(|s| s.unread));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn turn_hooks_do_not_block_the_ui_thread() {
    let (mut state, dir) = fresh_state("hooks-async");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(workspace.join(".lumen"));
    let _ = fs::write(
        workspace.join(".lumen/hooks.json"),
        r#"{"on_turn_complete":["while [ ! -e release ]; do sleep 0.01; done; exit 3"]}"#,
    );
    trust_workspace_hooks(&state, &workspace);
    let id = state.sessions[0].id.clone();
    // The hook parks until released: `complete_attention_in` returning with the hook still running
    // proves it did not run inline.
    state.complete_attention_in(&id, &workspace, "Turn complete", "done", "turn");
    assert!(!state.status.starts_with("Hook failed"), "hook ran inline");
    release(&workspace);
    assert!(wait_until(|| {
        state.tick();
        state.status.starts_with("Hook failed")
    }));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pending_hooks_keep_the_app_awake_until_they_finish() {
    let (mut state, dir) = fresh_state("hooks-pending");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(workspace.join(".lumen"));
    let _ = fs::write(
        workspace.join(".lumen/hooks.json"),
        r#"{"on_turn_complete":["sleep 0.3"]}"#,
    );
    trust_workspace_hooks(&state, &workspace);
    let id = state.sessions[0].id.clone();
    state.complete_attention_in(&id, &workspace, "Turn complete", "done", "turn");
    assert!(
        state.has_pending_io(),
        "ask/CLI must wait for hooks before exiting"
    );
    let t0 = Instant::now();
    let ok = wait_until(|| {
        state.tick();
        !state.has_pending_io()
    });
    assert!(
        ok,
        "pending after {:?}: scans={} open={} diag={} draft={} hooks={} appr={}",
        t0.elapsed(),
        state.tree.pending_scans,
        state.tree.pending_open,
        state.diag.running,
        state.draft_dirty,
        state.approval.hooks_running.load(Ordering::SeqCst),
        state.approval.gate.pending_count()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn subagent_count_and_history_are_bounded() {
    let (mut state, dir) = fresh_state("agent-caps");
    for id in 1..=MAX_ACTIVE_AGENTS as u32 {
        state.agents.push(running_agent(id));
    }
    assert!(state.spawn_agent(AgentRole::Worker, "one more").is_none());
    assert!(
        state.status.starts_with("Too many running agents"),
        "{}",
        state.status
    );
    state.agents.clear();
    for id in 1..=(MAX_FINISHED_AGENTS as u32 + 10) {
        let mut run = running_agent(id);
        run.status = RunState::Done;
        state.agents.push(run);
    }
    state.agents.push(running_agent(999));
    state.selected_agent = Some(1);
    state.prune_finished_agents();
    assert_eq!(
        state
            .agents
            .iter()
            .filter(|r| !r.status.is_active())
            .count(),
        MAX_FINISHED_AGENTS
    );
    assert!(
        state.agents.iter().any(|r| r.id == 999),
        "running agents are never pruned"
    );
    assert!(
        state.agents.iter().all(|r| r.id != 1),
        "oldest finished run goes first"
    );
    assert_eq!(state.selected_agent, None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn approval_decisions_report_unknown_ids_and_apply_known_ones() {
    let (mut state, _dir) = fresh_state("flow-approval");
    state.decide_approval(42, ApprovalDecision::Approve);
    assert_eq!(state.status, "Approval #42 is no longer pending");
    state.decide_approval(42, ApprovalDecision::Deny);
    assert_eq!(state.status, "Approval #42 is no longer pending");
}

#[test]
fn a_turn_parked_on_approval_does_not_demand_frame_rate_polling() {
    let (mut state, _dir) = fresh_state("approval-idle");
    state.scene_approval_full();
    assert!(state.busy());
    assert!(wait_until(|| {
        state.tick();
        state.waiting_on_approval_only()
    }));
    state.agents.push(running_agent(77));
    assert!(
        !state.waiting_on_approval_only(),
        "a running sub-agent still animates"
    );
    // Dropping the state flushes its saves: it must happen before the directory guard removes `dir`.
    drop(state);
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
