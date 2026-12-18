//! State tests: keep-awake, automation pre-checks, session fork rows, inbox clearing and worker-sheet scroll.

use std::fs;
use std::sync::atomic::Ordering;

use lumen_integrations::keepawake::KeepAwakeMode;

use super::support::*;
use crate::model::*;
use crate::*;

#[test]
fn busy_keepawake_ignores_drafts_and_scans_but_follows_agent_turns() {
    let (mut state, dir) = fresh_state("busy-awake");
    state.set_keepawake_mode(KeepAwakeMode::Busy);
    state.draft_dirty = true;
    state.tree.pending_scans = 2;
    state.tick();
    assert!(
        state.keepawake_guard.is_none(),
        "drafts and file scans must not hold the machine awake"
    );
    state.simulate_turn(None);
    state.tick();
    assert!(state.keepawake_guard.is_some());
    state.end_simulated_turn();
    state.tick();
    assert!(state.keepawake_guard.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn automation_precheck_runs_off_the_ui_thread() {
    let (mut state, dir) = fresh_state("automation-job");
    let workspace = dir.join("workspace");
    state.automations.data_dir = state.data_dir.clone();
    let added = lumen_workspace::automations::add(
        &mut state.automations,
        "Slow check",
        "* * * * *",
        &workspace.display().to_string(),
        "hello",
        "while [ ! -e release ]; do sleep 0.01; done; exit 1",
    );
    let id = added.map(|a| a.id).unwrap_or_default();
    // The precheck parks until released: `run_automation` returning with the job pending proves it
    // does not run the precheck inline.
    let message = state.run_automation(&id);
    assert!(state.automation_job.is_some(), "precheck ran inline");
    assert_eq!(
        message.as_deref(),
        Ok(&*format!("Automation {id} · checking"))
    );
    assert!(state.run_automation(&id).is_err(), "second run must wait");
    release(&workspace);
    wait_for(&mut state, |s| s.automation_job.is_none());
    assert!(state.automation_job.is_none());
    assert!(
        state.status.contains("skipped_precheck"),
        "{}",
        state.status
    );
    let runs = lumen_workspace::automations::history(&state.data_dir, 5);
    assert_eq!(runs.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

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
    assert_eq!(state.sessions.len(), 1);
    assert!(state.fork_session_at(1));
    let fork = state.active_session().cloned();
    assert_eq!(fork.as_ref().map(|s| s.messages.len()), Some(2));
    assert_eq!(fork.and_then(|s| s.parent_id), Some(source_id.clone()));
    let source = state.sessions.iter().find(|s| s.id == source_id);
    assert_eq!(
        source.map(|s| s.messages.len()),
        Some(4),
        "source is untouched"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clear_inbox_entry_removes_one_and_persists() {
    let (mut state, dir) = fresh_state("inbox-entry");
    state.push_inbox("a", "first", "turn", "s");
    state.push_inbox("b", "second", "turn", "s");
    let before = state.inbox.len();
    assert!(!state.clear_inbox_entry(before));
    let removed = state.inbox[0].body.clone();
    assert!(state.clear_inbox_entry(0));
    assert_eq!(state.inbox.len(), before - 1);
    assert!(state.inbox.iter().all(|entry| entry.body != removed));
    let reloaded = State::new_with_data_dir(state.data_dir.clone());
    assert_eq!(reloaded.inbox.len(), before - 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn worker_sheet_scroll_clamps_to_measured_content() {
    let (mut state, dir) = fresh_state("worker-measure");
    state.scene_multi_agent();
    state.open_worker_sheet(2);
    state.set_worker_sheet_content_height(300.0, 200.0);
    assert_eq!(state.max_worker_sheet_scroll(), 100.0);
    state.set_worker_sheet_content_height(100.0, 200.0);
    assert_eq!(state.max_worker_sheet_scroll(), 0.0);
    state.close_worker_sheet();
    state.open_worker_sheet(2);
    assert!(
        state.max_worker_sheet_scroll() > 0.0,
        "unmeasured falls back to the estimate"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn adding_an_automation_reports_a_failed_save() {
    let (mut state, dir) = fresh_state("automation-save-failed");
    // A regular file where the store directory should be: the save cannot create it.
    let blocker = dir.join("not-a-directory");
    fs::write(&blocker, "x").expect("write the blocker file");
    state.automations.data_dir = blocker;
    state.handle_automations_command("add Nightly --schedule '* * * * *' --prompt hello");
    assert!(
        state.status.kind().is_error() && state.status.text().contains("failed to create"),
        "a failed save must not read as success: {}",
        state.status
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn toast_stack_groups_bursts_and_respects_auto_dismiss_rules() {
    let (mut state, dir) = fresh_state("toast-stack");
    state.store.clock.freeze();
    let session = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    state.push_toast(ToastKind::Agent, "Worker #1 done", "first", &session, None);
    state.push_toast(ToastKind::Agent, "Worker #2 done", "second", &session, None);
    let agent_id = state
        .toasts()
        .first()
        .map(|toast| toast.id)
        .unwrap_or_default();
    assert_eq!(
        state.toasts().len(),
        1,
        "same-session agents collapse into one card"
    );
    assert_eq!(state.toasts()[0].count, 2);
    assert_eq!(state.toasts()[0].title, "Worker #2 done");
    state.push_toast(ToastKind::Job, "Copy finished", "12 items", &session, None);
    state.push_toast(
        ToastKind::Error,
        "Build failed",
        "exit code 1",
        &session,
        None,
    );
    assert_eq!(state.toasts().len(), 3);
    assert_eq!(state.toasts()[0].kind, ToastKind::Error);
    state.store.clock.advance(Duration::from_secs(9));
    state.tick();
    assert!(
        state.toasts().iter().all(|toast| toast.id != agent_id),
        "info cards fade after their ttl"
    );
    assert_eq!(
        state.toasts().len(),
        1,
        "errors stay until dismissed while job and agent cards fade"
    );
    assert_eq!(state.toasts()[0].kind, ToastKind::Error);
    let error_id = state.toasts()[0].id;
    assert!(state.dismiss_toast(error_id));
    assert!(!state.dismiss_toast(error_id));
    assert!(state.toasts().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn opening_and_approving_a_toast_targets_the_source_session_and_pending_call() {
    let (mut state, dir) = fresh_state("toast-actions");
    state.new_session();
    let first = state.sessions[0].id.clone();
    let id = state.push_toast(ToastKind::Turn, "Turn complete", "done", &first, None);
    assert!(state.open_toast(id));
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert_eq!(state.active_session().map(|s| s.id.clone()), Some(first));
    assert!(state.toasts().is_empty());

    {
        let mut inner = state.approval.gate.inner.lock().unwrap();
        let approval_id = state.approval.gate.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        inner.pending.push(approvals::PendingApproval {
            id: approval_id,
            tool: "run_command".into(),
            detail: "cargo test".into(),
            preview: None,
            owner: approvals::MAIN_TURN_OWNER,
        });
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
    let cwd = state.cwd.clone();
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
    assert!(!status.badge_supported);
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
fn test_notification_and_error_job_paths_record_inbox_toasts_and_status() {
    let (mut state, dir) = fresh_state("notify-paths");
    state.set_window_focused(true);
    let inbox_before = state.inbox().len();
    state.send_test_notification();
    assert_eq!(state.inbox().len(), inbox_before + 1);
    assert_eq!(state.inbox()[0].title, "Test notification");
    assert_eq!(state.toasts()[0].kind, ToastKind::Test);
    assert!(
        state
            .status
            .text()
            .contains("desktop notifications are off"),
        "{}",
        state.status
    );
    state.set_notifications(true);
    state.send_test_notification();
    assert_eq!(state.status.text(), "Test notification sent");
    assert_eq!(
        state.notification_status().last_delivery.as_deref(),
        Some("test · sent")
    );
    state.record_job_done("Copy finished", "12 items copied.");
    assert_eq!(state.inbox()[0].kind, "job");
    assert_eq!(state.toasts()[0].kind, ToastKind::Job);
    state.record_error("Turn failed", "provider unreachable");
    assert_eq!(state.inbox()[0].kind, "error");
    assert_eq!(state.toasts()[0].kind, ToastKind::Error);
    // The live test has a focused window, so attention events are suppressed by focus.
    let session = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    let cwd = state.cwd.clone();
    state.complete_attention_in(&session, &cwd, "Agent done", "ok", "agent");
    assert!(
        state
            .toasts()
            .iter()
            .any(|toast| toast.kind == ToastKind::Agent)
    );
    assert_eq!(
        state.notification_delivery_for("agent").blocked,
        Some(DeliveryBlock::WindowFocused)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn inbox_filters_clear_read_and_slash_commands_work() {
    let (mut state, dir) = fresh_state("inbox-filters");
    state.push_inbox("Turn done", "finished", "turn", "s1");
    state.push_inbox("Agent done", "worker", "agent", "s1");
    state.push_inbox("Approval needed", "run", "approval", "s1");
    state.push_inbox("Build failed", "error", "error", "s1");
    state.push_inbox("Copy finished", "job", "job", "s1");
    assert_eq!(state.inbox_filter_count(InboxFilter::All), 5);
    assert_eq!(state.inbox_filter_count(InboxFilter::Agent), 1);
    assert_eq!(state.inbox_filter_count(InboxFilter::Unread), 5);
    state.toggle_inbox_unread(0);
    assert_eq!(state.inbox_filter_count(InboxFilter::Unread), 4);
    state.set_inbox_filter(InboxFilter::Agent);
    let filtered = state.inbox_filtered();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].0, 3, "index stays in the full inbox");
    assert_eq!(filtered[0].1.title, "Agent done");
    state.handle_command("/inbox filter error");
    assert_eq!(state.inbox_filter(), InboxFilter::Error);
    assert_eq!(state.center_tab(), CenterTab::Inbox);
    state.set_inbox_filter(InboxFilter::All);
    assert_eq!(state.clear_read_inbox(), 1);
    assert_eq!(state.inbox().len(), 4);
    assert_eq!(state.clear_read_inbox(), 0);
    state.handle_command("/inbox clear read");
    assert_eq!(state.inbox().len(), 4);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn notify_slash_command_controls_dnd_quiet_hours_and_path_mute() {
    let (mut state, dir) = fresh_state("notify-slash");
    state.handle_command("/notify dnd on");
    assert!(state.dnd_active());
    state.handle_command("/notify dnd off");
    assert!(!state.dnd_active());
    state.handle_command("/notify quiet 23:00-06:30");
    assert!(state.settings_ui().prefs().quiet_hours);
    assert_eq!(state.settings_ui().prefs().quiet_start, 23 * 60);
    assert_eq!(state.settings_ui().prefs().quiet_end, 6 * 60 + 30);
    state.handle_command("/notify quiet off");
    assert!(!state.settings_ui().prefs().quiet_hours);
    state.handle_command("/notify mute /tmp/some-other-workspace");
    assert!(
        state
            .muted_workspace_paths()
            .iter()
            .any(|path| path == "/tmp/some-other-workspace")
    );
    state.handle_command("/notify unmute /tmp/some-other-workspace");
    assert!(
        !state
            .muted_workspace_paths()
            .iter()
            .any(|path| path == "/tmp/some-other-workspace")
    );
    let _ = fs::remove_dir_all(&dir);
}
