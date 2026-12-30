//! State tests: keep-awake, automation pre-checks, session fork rows, inbox clearing and worker-sheet scroll.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::support::*;
use crate::model::*;
use crate::*;

#[test]
fn fork_session_at_keeps_messages_through_the_assistant_row() {
    let (mut state, dir) = fresh_state("fork-at");
    if let Some(session) = state.active_session_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("one"));
        session.messages.push(Msg::assistant("a1"));
        session.messages.push(Msg::user("two"));
        session.messages.push(Msg::assistant("a2"));
    }
    let source_id = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert!(!state.fork_session_at(0), "user rows are not fork points");
    assert!(!state.fork_session_at(9));
    assert_eq!(state.chats.sessions.len(), 1);
    assert!(state.fork_session_at(1));
    let fork = state.active_session().cloned();
    assert_eq!(fork.as_ref().map(|s| s.messages.len()), Some(2));
    assert_eq!(fork.and_then(|s| s.parent_id), Some(source_id.clone()));
    let source = state.chats.sessions.iter().find(|s| s.id == source_id);
    assert_eq!(
        source.map(|s| s.messages.len()),
        Some(4),
        "source is untouched"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn opening_and_approving_a_toast_targets_the_source_session_and_pending_call() {
    let (mut state, dir) = fresh_state("toast-actions");
    state.new_session();
    let first = state.chats.sessions[0].id.clone();
    let id = state.push_toast(ToastKind::Turn, "Turn complete", "done", &first, None);
    assert!(state.open_toast(id));
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert_eq!(state.active_session().map(|s| s.id.clone()), Some(first));
    assert!(state.toasts().is_empty());

    {
        let mut inner = state.chat.approval.gate.inner.lock().unwrap();
        let approval_id = state
            .chat
            .approval
            .gate
            .next_id
            .fetch_add(1, Ordering::Relaxed)
            + 1;
        inner.pending.push(Arc::new(approvals::PendingApproval {
            id: approval_id,
            tool: "run_command".into(),
            detail: "cargo test".into(),
            preview: None,
            owner: approvals::MAIN_TURN_OWNER,
        }));
    }
    assert!(state.sync_approval_notifications());
    let approval_toast = state
        .toasts()
        .iter()
        .find(|toast| toast.kind == ToastKind::Approval)
        .cloned()
        .expect("approval toast");
    assert!(approval_toast.approval_id.is_some());
    let approval_id = approval_toast.approval_id.unwrap_or(0);
    let inbox_before = state.inbox().len();
    // Re-syncing with the same pending call does not add another card or inbox row.
    assert!(!state.sync_approval_notifications());
    assert_eq!(state.inbox().len(), inbox_before);
    // Dismissing the card keeps the approval pending; it is not raised again.
    let toast_id = approval_toast.id;
    assert!(state.dismiss_toast(toast_id));
    assert!(!state.sync_approval_notifications());
    assert_eq!(state.pending_approvals().len(), 1);
    // Replace the card and approve it through the action.
    let toast_id = state.push_toast(
        ToastKind::Approval,
        "Approval needed",
        "cargo test",
        "",
        Some(approval_id),
    );
    assert!(state.approve_toast(toast_id));
    assert!(state.pending_approvals().is_empty());
    assert!(state.status.text().contains("Approved"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn delivery_policy_honours_events_focus_mute_dnd_and_quiet_hours() {
    let (mut state, dir) = fresh_state("notify-policy");
    let cwd = state.ws.cwd.clone();
    assert_eq!(
        state.delivery_decision("turn", &cwd, false).blocked,
        Some(DeliveryBlock::GlobalOff)
    );
    state.set_notifications(true);
    assert_eq!(
        state.delivery_decision("turn", &cwd, false).blocked,
        Some(DeliveryBlock::WindowFocused)
    );
    state.set_window_focused(false);
    let ready = state.delivery_decision("turn", &cwd, false);
    assert!(ready.desktop, "{ready:?}");
    assert_eq!(ready.blocked, None);
    // The explicit test button ignores foreground focus.
    assert!(state.delivery_decision("test", &cwd, true).desktop);
    // Per-event toggles.
    state.set_notify_event(NotifyEvent::AgentComplete, false);
    assert_eq!(
        state.delivery_decision("agent", &cwd, false).blocked,
        Some(DeliveryBlock::EventOff)
    );
    assert!(state.delivery_decision("turn", &cwd, false).desktop);
    state.set_notify_agent(true);
    // Workspace mute.
    state.set_workspace_muted(true);
    assert_eq!(
        state.delivery_decision("turn", &cwd, false).blocked,
        Some(DeliveryBlock::WorkspaceMuted)
    );
    state.set_workspace_muted(false);
    // Manual do-not-disturb.
    state.set_dnd(true);
    assert_eq!(
        state.delivery_decision("turn", &cwd, false).blocked,
        Some(DeliveryBlock::DoNotDisturb)
    );
    state.set_dnd(false);
    // Scheduled quiet hours across midnight; the pinned clock makes it deterministic.
    state.set_quiet_hours_range(22 * 60, 7 * 60);
    state.set_quiet_hours(true);
    state.set_notify_clock_minutes(Some(23 * 60 + 30));
    assert!(state.quiet_hours_active());
    assert_eq!(
        state.delivery_decision("turn", &cwd, false).blocked,
        Some(DeliveryBlock::QuietHours)
    );
    state.set_notify_clock_minutes(Some(12 * 60));
    assert!(!state.quiet_hours_active());
    assert!(state.delivery_decision("turn", &cwd, false).desktop);
    state.set_quiet_hours(false);
    // Status card reports the platform, backend, badge reason and live state.
    let status = state.notification_status();
    assert!(!status.platform.is_empty());
    assert!(!status.backend.is_empty());
    assert!(status.desktop_supported);
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        assert_eq!(status.badge_supported, cfg!(target_os = "macos"));
    }
    assert!(!status.badge_note.is_empty());
    assert!(!status.permission_note.is_empty());
    assert!(status.enabled);
    assert!(status.turn_enabled && status.agent_enabled && status.approval_enabled);
    assert!(status.error_enabled && status.job_enabled);
    assert_eq!(status.quiet_window, "22:00 to 07:00");
    assert!(status.desktop_ready);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn terminal_agent_notice_opens_its_pane() {
    let (mut state, _dir) = fresh_state("pane-notice");
    let key = state.terminal_pane_key();
    let cwd = state.ws.cwd.to_string_lossy().into_owned();
    let target = dashboard::agent_rows::pane_target(&cwd, &key);
    state.push_toast(ToastKind::Approval, "needs you", "", &target, None);
    let id = state.toasts()[0].id;
    assert!(state.open_toast(id));
    assert_eq!(state.center_tab(), CenterTab::Terminal);
}
