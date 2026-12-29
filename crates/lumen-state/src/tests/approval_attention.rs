//! Drafts per session, and how waiting approvals are announced, counted and reached.

use std::sync::Arc;

use lumen_provider::{ApprovalDecision, ApprovalRequest};

use super::support::*;
use crate::approvals::{MAIN_TURN_OWNER, Owner, PendingApproval};
use crate::attention::folder_name;
use crate::*;
use lumen_provider::approval_risk::ApprovalRisk;

fn pend(state: &mut State, id: u64, owner: Owner, detail: &str) {
    if let Ok(mut inner) = state.chat.approval.gate.inner.lock() {
        inner.pending.push(std::sync::Arc::new(PendingApproval {
            id,
            tool: "Bash".into(),
            detail: detail.into(),
            preview: None,
            owner,
        }));
    }
}

fn index_of(state: &State, id: &str) -> usize {
    state
        .chats
        .sessions
        .iter()
        .position(|session| session.id == id)
        .unwrap_or_default()
}

fn select(state: &mut State, id: &str) {
    let index = index_of(state, id);
    state.select_session(index);
}

#[test]
fn each_session_keeps_its_own_draft() {
    let (mut state, _dir) = fresh_state("draft-per-session");
    let first = active_id(&state);
    state.insert_draft("for the first agent");
    state.new_session();
    let second = active_id(&state);
    assert_eq!(
        state.composer.draft, "",
        "text must not follow to another agent"
    );
    state.insert_draft("for the second");
    select(&mut state, &first);
    assert_eq!(state.composer.draft, "for the first agent");
    select(&mut state, &second);
    assert_eq!(state.composer.draft, "for the second");
    assert_eq!(state.composer.cursor, state.composer.draft.len());
}

#[test]
fn parked_drafts_survive_a_restart_and_a_delete() {
    let (mut state, dir) = fresh_state("draft-restart");
    let first = active_id(&state);
    state.insert_draft("one");
    state.new_session();
    state.insert_draft("two");
    state.save();
    state.save_draft();
    drop(state);
    let mut state = State::new_with_data_dir(dir.join("data"));
    // A headless state leaves the sidecar to the host; load it as startup does.
    state.load_draft_sidecar();
    assert_eq!(state.composer.draft, "two");
    select(&mut state, &first);
    assert_eq!(state.composer.draft, "one");
    state.delete_current_now(false);
    assert_eq!(
        state.composer.draft, "two",
        "the next session shows its own draft"
    );
}

#[test]
fn a_burst_never_drops_a_sessions_first_approval() {
    let (mut state, _dir) = fresh_state("banner-burst");
    state.set_window_focused(false);
    state.attention.notifications = true;
    let cwd = state.ws.cwd.clone();
    for n in 0..8 {
        let decision = state.dispatch_scoped("approval", &cwd, "t", "w", false, &format!("s{n}"));
        assert!(decision.desktop, "session {n}");
    }
    let before = state.sent_banners().len();
    for _ in 0..3 {
        let again = state.dispatch_scoped("approval", &cwd, "u", "w", false, "s0");
        assert!(!again.desktop);
    }
    assert_eq!(state.sent_banners().len(), before + 1, "one summary");
    assert!(state.sent_banners()[before].0.contains('8'));
}

#[test]
fn banners_name_the_workspace_and_never_the_command() {
    let (mut state, _dir) = fresh_state("banner-body");
    state.set_window_focused(false);
    state.attention.notifications = true;
    pend(&mut state, 1, MAIN_TURN_OWNER, "curl -H 'token: hunter2' x");
    state.sync_approval_notifications();
    let (title, body) = state.sent_banners()[0].clone();
    assert!(!title.contains("hunter2") && !body.contains("hunter2"));
    assert_eq!(body, folder_name(&state.ws.cwd));
}

#[test]
fn a_risky_call_is_never_always_allowed() {
    let (mut state, _dir) = fresh_state("risk-gate");
    let gate = Arc::clone(&state.chat.approval.gate);
    let waiter = std::thread::spawn(move || {
        let mut request = ApprovalRequest::tool("Bash", "git push --force");
        request.always_label = Some("Always allow git".into());
        gate.request(MAIN_TURN_OWNER, request)
    });
    assert!(wait_until(|| !state.pending_approvals().is_empty()));
    let id = state.pending_approvals()[0].id;
    assert_eq!(state.approval_risk(id), Some(ApprovalRisk::ForcePush));
    assert_eq!(state.chat.approval.gate.extra(id).always_label, None);
    state.decide_approval(id, ApprovalDecision::ApproveAlways);
    assert_eq!(
        waiter.join().unwrap_or(ApprovalDecision::Deny),
        ApprovalDecision::Approve
    );
}

#[test]
fn a_decision_counts_once_and_settles_when_answered() {
    let (mut state, _dir) = fresh_state("count-once");
    pend(&mut state, 1, MAIN_TURN_OWNER, "ls");
    state.sync_approval_notifications();
    assert_eq!(
        state.attention_count(),
        1,
        "{:?}",
        state.attention_items().len()
    );
    state.decide_approval(1, ApprovalDecision::Approve);
    state.sync_approval_notifications();
    assert_eq!(state.attention_count(), 0);
}

#[test]
fn the_next_waiting_agent_is_reached_and_a_shared_click_shows_the_list() {
    let (mut state, _dir) = fresh_state("next-waiting");
    let first = active_id(&state);
    state.new_session();
    let second = active_id(&state);
    state.fleet.bind_chat(1, first.clone());
    state.fleet.bind_chat(2, second.clone());
    pend(&mut state, 1, Owner::Agent(1), "ls");
    pend(&mut state, 2, Owner::Agent(2), "pwd");
    state.next_waiting_agent();
    assert_eq!(active_id(&state), first);
    state.next_waiting_agent();
    assert_eq!(active_id(&state), second);
    state.next_waiting_agent();
    assert_eq!(active_id(&state), first);

    state.sync_approval_notifications();
    state.open_clicked_notice(&second);
    assert_eq!(state.ws.nav.overlay, NavOverlay::Attention);
    assert_eq!(active_id(&state), first, "no guessing which banner it was");
}
