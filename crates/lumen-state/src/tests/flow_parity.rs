//! Session row states, the decision trail, accept-edits and the sessions search.

use std::sync::Arc;

use lumen_core::session::Msg;
use lumen_provider::{
    ApprovalContext, ApprovalDecision, ApprovalKind, ApprovalPreview, ApprovalRequest, HarnessMode,
};

use super::support::*;
use crate::approvals::{MAIN_TURN_OWNER, Owner, PendingApproval};
use crate::workspaces::AgentMarkState;
use crate::*;

#[test]
fn a_session_row_says_waiting_or_failed_and_nothing_when_idle() {
    let (mut state, _dir) = fresh_state("row-state");
    let index = state.active_index();
    assert_eq!(state.session_state(index), None);
    let mut failed = Msg::assistant("no");
    failed.error = true;
    state.chats.sessions[index].messages.push(failed);
    assert_eq!(state.session_state(index), Some(AgentMarkState::Failed));
    state
        .fleet
        .bind_chat(7, state.chats.sessions[index].id.clone());
    if let Ok(mut inner) = state.chat.approval.gate.inner.lock() {
        inner.pending.push(std::sync::Arc::new(PendingApproval {
            id: 1,
            tool: "Bash".into(),
            detail: "ls".into(),
            preview: None,
            owner: Owner::Agent(7),
        }));
    }
    assert_eq!(state.session_state(index), Some(AgentMarkState::Waiting));
}

#[test]
fn an_allow_or_deny_stays_in_the_transcript() {
    let (mut state, _dir) = fresh_state("decision-trail");
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::assistant(""));
    let gate = Arc::clone(&state.chat.approval.gate);
    let asking = std::thread::spawn(move || {
        gate.request(
            MAIN_TURN_OWNER,
            ApprovalRequest {
                tool: "Edit".into(),
                detail: "src/main.rs".into(),
                preview: None,
                kind: ApprovalKind::Tool,
                always_label: None,
                context: ApprovalContext::default(),
            },
        )
    });
    let id = loop {
        if let Some(item) = state.pending_approvals().first() {
            break item.id;
        }
        std::thread::yield_now();
    };
    state.decide_approval(id, ApprovalDecision::Deny);
    assert!(asking.join().is_ok());
    let decisions = &state.chats.sessions[index].messages[0].decisions;
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].tool, "Edit");
    assert!(!decisions[0].allowed);
}

#[test]
fn accept_edits_allows_a_plain_edit_and_still_asks_for_a_command() {
    let (mut state, _dir) = fresh_state("accept-edits");
    state.models.mode = HarnessMode::AcceptEdits;
    let Some(hook) = state.approval_hook(MAIN_TURN_OWNER) else {
        panic!("a hook");
    };
    let request = |preview: Option<ApprovalPreview>, tool: &str, detail: &str| ApprovalRequest {
        tool: tool.into(),
        detail: detail.into(),
        preview,
        kind: ApprovalKind::Tool,
        always_label: None,
        context: ApprovalContext::default(),
    };
    let edit = request(
        Some(ApprovalPreview {
            files: Vec::new(),
            truncated: false,
            full: Default::default(),
        }),
        "Edit",
        "src/main.rs",
    );
    assert!(matches!(hook(edit), ApprovalDecision::Approve));
    let command = request(None, "Bash", "cargo test");
    let asking = std::thread::spawn(move || hook(command));
    let id = loop {
        if let Some(item) = state.pending_approvals().first() {
            break item.id;
        }
        std::thread::yield_now();
    };
    state.decide_approval(id, ApprovalDecision::Deny);
    assert!(asking.join().is_ok());
    assert_eq!(
        HarnessMode::parse(HarnessMode::AcceptEdits.as_str()),
        Some(HarnessMode::AcceptEdits)
    );
}

#[test]
fn the_sessions_search_matches_title_and_last_message() {
    let (mut state, _dir) = fresh_state("session-search");
    let entry = |id: &str, title: &str, preview: &str| AgentSessionEntry {
        agent: "claude",
        id: id.to_owned(),
        title: title.to_owned(),
        updated: 1,
        tokens: 0,
        model: String::new(),
        preview: preview.to_owned(),
    };
    state.set_agent_sessions_for_scene(vec![
        entry("a", "Fix totals", "rounding is right now"),
        entry("b", "Fix totals", "the cart page renders"),
    ]);
    state.set_agent_session_query("CART");
    let shown: Vec<&str> = state
        .agent_sessions_shown()
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(shown, ["b"]);
}
