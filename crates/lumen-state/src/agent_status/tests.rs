//! Golden state-machine, precedence, quiet-gate and State-glue tests for external agent status.

use super::*;
use crate::State;
use crate::notify::ToastKind;
use crate::workspaces::AgentMarkState;
use lumen_terminal::terminal::{
    BlockedKind, ProgramState, ProgramStatusEvent, ProgramStatusReport, ReportedState,
};
use serde_json::json;

fn update(event: &str, extra: serde_json::Value, pane: &str, now: u64) -> HookUpdate {
    let mut body = json!({"hook_event_name": event, "cwd": "/work/app"});
    if let (Some(target), Some(source)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    normalize_hook("claude", &body, pane, now).expect("normalisable hook")
}

fn report(
    state: ProgramState,
    kind: Option<BlockedKind>,
    app: Option<&str>,
) -> ProgramStatusReport {
    ProgramStatusReport {
        id: None,
        state: ReportedState::State(state),
        kind,
        progress: None,
        app: app.map(str::to_owned),
        title: None,
        msg: None,
    }
}

#[test]
fn golden_hook_turn_sequence_and_done_quiet_gate() {
    let mut store = AgentStatusStore::new();
    let pane = "pane:1";
    let mut now = 1_000;
    store.apply_hook(
        update(
            "UserPromptSubmit",
            json!({"prompt": "fix tests", "session_id": "s1"}),
            pane,
            now,
        ),
        now,
    );
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Working)
    );
    assert!(store.drain_notices().is_empty());

    now += 10;
    store.apply_hook(
        update(
            "PreToolUse",
            json!({"tool_name": "Bash", "tool_input": {"command": "cargo test"}}),
            pane,
            now,
        ),
        now,
    );
    let row = store.row(pane).expect("row");
    assert_eq!(row.payload.tool_name.as_deref(), Some("Bash"));
    assert_eq!(row.payload.tool_input.as_deref(), Some("cargo test"));

    now += 10;
    store.apply_hook(
        update("PermissionRequest", json!({"tool_name": "Bash"}), pane, now),
        now,
    );
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Waiting)
    );
    let notices = store.drain_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].transition, StatusTransition::NeedsInput);

    now += 10;
    store.apply_hook(
        update(
            "PostToolUse",
            json!({"tool_name": "Bash", "tool_use_id": "t1"}),
            pane,
            now,
        ),
        now,
    );
    let row = store.row(pane).expect("row");
    assert_eq!(row.state(), Some(AgentStatusState::Working));
    assert_eq!(
        row.payload.tool_name, None,
        "post tool clears the tool snapshot"
    );
    assert!(
        store.drain_notices().is_empty(),
        "approval resume is not news"
    );

    now += 10;
    let stop_at = now;
    store.apply_hook(
        update(
            "Stop",
            json!({"last_assistant_message": "All green."}),
            pane,
            now,
        ),
        now,
    );
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Done)
    );
    assert!(
        store.drain_notices().is_empty(),
        "done waits the quiet window"
    );
    store.tick(stop_at + AGENT_DONE_QUIET_MS - 1);
    assert!(store.drain_notices().is_empty());
    store.tick(stop_at + AGENT_DONE_QUIET_MS);
    let notices = store.drain_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].transition, StatusTransition::TurnFinished);
    assert_eq!(notices[0].detail.as_deref(), Some("fix tests"));

    // A plugin tool hook after Stop never reopens the turn.
    store.apply_hook(
        update(
            "PostToolUse",
            json!({"tool_name": "mcp__x"}),
            pane,
            stop_at + 2_000,
        ),
        stop_at + 2_000,
    );
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Done)
    );
}

#[test]
fn golden_done_bounce_swallows_the_finished_notice() {
    let mut store = AgentStatusStore::new();
    let pane = "pane:1";
    store.apply_hook(
        update("UserPromptSubmit", json!({"prompt": "work"}), pane, 100),
        100,
    );
    store.apply_hook(update("Stop", json!({}), pane, 200), 200);
    // Done -> working inside the quiet window cancels the pending finish.
    store.apply_hook(
        update("UserPromptSubmit", json!({"prompt": "next"}), pane, 500),
        500,
    );
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Working)
    );
    store.tick(1_700);
    assert!(store.drain_notices().is_empty());
    // A later stop completes normally.
    store.apply_hook(update("Stop", json!({}), pane, 2_000), 2_000);
    store.tick(3_500);
    let notices = store.drain_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].transition, StatusTransition::TurnFinished);
}

#[test]
fn golden_cancellation_and_failure_verdicts() {
    let mut store = AgentStatusStore::new();
    let pane = "pane:1";
    store.apply_hook(
        update("UserPromptSubmit", json!({"prompt": "a"}), pane, 100),
        100,
    );
    store.apply_hook(
        update("Stop", json!({"is_interrupt": true}), pane, 200),
        200,
    );
    store.tick(2_000);
    assert!(
        store.drain_notices().is_empty(),
        "stopped by the user is not news"
    );

    store.apply_hook(
        update("UserPromptSubmit", json!({"prompt": "b"}), pane, 3_000),
        3_000,
    );
    store.apply_hook(
        update("StopFailure", json!({"error": "rate_limit"}), pane, 3_100),
        3_100,
    );
    store.tick(4_600);
    let notices = store.drain_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].transition, StatusTransition::Errored);
    assert_eq!(notices[0].outcome, Some(AgentOutcome::Failure));
}

#[test]
fn golden_auth_block_quiet_gate_and_escalation() {
    let mut store = AgentStatusStore::new();
    let pane = "pane:2";
    store.apply_program_status(
        pane,
        ProgramStatusEvent::Report(report(
            ProgramState::Blocked,
            Some(BlockedKind::Auth),
            Some("agy"),
        )),
        1_000,
    );
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Blocked)
    );
    assert!(
        store.drain_notices().is_empty(),
        "auth spikes wait 3 seconds"
    );
    store.tick(3_999);
    assert!(store.drain_notices().is_empty());
    store.tick(4_000);
    let notices = store.drain_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].transition, StatusTransition::NeedsInput);

    // A waiting escalation publishes immediately and cancels the auth hold.
    let other = "pane:3";
    store.apply_program_status(
        other,
        ProgramStatusEvent::Report(report(
            ProgramState::Blocked,
            Some(BlockedKind::Auth),
            Some("claude"),
        )),
        5_000,
    );
    store.apply_program_status(
        other,
        ProgramStatusEvent::Report(report(
            ProgramState::Blocked,
            Some(BlockedKind::Question),
            Some("claude"),
        )),
        5_100,
    );
    assert_eq!(
        store.row(other).expect("row").state(),
        Some(AgentStatusState::Waiting)
    );
    let notices = store.drain_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].transition, StatusTransition::NeedsInput);
    store.tick(8_500);
    assert!(
        store.drain_notices().is_empty(),
        "no delayed duplicate after escalation"
    );
}

#[test]
fn golden_osc_report_projection_and_probe_lifetimes() {
    let mut store = AgentStatusStore::new();
    let pane = "pane:4";
    store.apply_program_status(
        pane,
        ProgramStatusEvent::Report(report(ProgramState::Working, None, Some("claude-code"))),
        1_000,
    );
    let row = store.row(pane).expect("row");
    assert_eq!(row.origin, StatusOrigin::Osc);
    assert_eq!(row.agent_type(), "claude");
    assert_eq!(row.state(), Some(AgentStatusState::Working));
    assert_eq!(
        row.program_status.as_ref().map(|facet| facet.state),
        Some(ProgramState::Working)
    );

    store.apply_program_status(
        pane,
        ProgramStatusEvent::Report(report(
            ProgramState::Blocked,
            Some(BlockedKind::Permission),
            Some("claude-code"),
        )),
        1_100,
    );
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Waiting)
    );
    let notices = store.drain_notices();
    assert_eq!(
        notices.last().map(|n| n.transition),
        Some(StatusTransition::NeedsInput)
    );

    store.apply_program_status(
        pane,
        ProgramStatusEvent::Report(report(ProgramState::Done, None, Some("claude-code"))),
        1_200,
    );
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Done)
    );
    store.tick(2_700);
    assert!(
        store
            .drain_notices()
            .iter()
            .any(|n| n.transition == StatusTransition::TurnFinished)
    );

    // A new shell prompt ends the program and drops its OSC-owned row without a finish notice.
    store.apply_program_status(pane, ProgramStatusEvent::PromptStart, 3_000);
    assert!(store.row(pane).is_none());
    assert!(store.drain_removed().contains(&pane.to_owned()));
}

#[test]
fn golden_hooks_beat_osc_and_silence_yields_after_two_minutes() {
    let mut store = AgentStatusStore::new();
    let pane = "pane:5";
    store.apply_hook(
        update("UserPromptSubmit", json!({"prompt": "run"}), pane, 1_000),
        1_000,
    );
    // OSC working while the hook row is fresh keeps the hook owner but attaches the facet.
    store.apply_program_status(
        pane,
        ProgramStatusEvent::Report(report(ProgramState::Working, None, Some("claude-code"))),
        2_000,
    );
    let row = store.row(pane).expect("row");
    assert_eq!(row.origin, StatusOrigin::Hook);
    assert!(row.program_status.is_some());

    store.apply_hook(update("Stop", json!({}), pane, 3_000), 3_000);
    assert_eq!(store.row(pane).expect("row").origin, StatusOrigin::Hook);
    // OSC done/working within the silence window cannot overrule the hook's done.
    store.apply_program_status(
        pane,
        ProgramStatusEvent::Report(report(ProgramState::Working, None, Some("claude-code"))),
        4_000,
    );
    assert_eq!(store.row(pane).expect("row").origin, StatusOrigin::Hook);
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Done)
    );

    // The program rests (reports done); the replayed working still cannot overrule the hook.
    store.apply_program_status(
        pane,
        ProgramStatusEvent::Report(report(ProgramState::Done, None, Some("claude-code"))),
        4_500,
    );
    assert_eq!(store.row(pane).expect("row").origin, StatusOrigin::Hook);
    assert_eq!(
        store.row(pane).expect("row").state(),
        Some(AgentStatusState::Done)
    );
    // Work begun after the done, reported after two minutes of hook silence, takes the pane.
    let working_at = 3_000 + HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS + 10_000;
    store.apply_program_status(
        pane,
        ProgramStatusEvent::Report(report(ProgramState::Working, None, Some("claude-code"))),
        working_at,
    );
    let row = store.row(pane).expect("row");
    assert_eq!(row.origin, StatusOrigin::Osc);
    assert_eq!(row.state(), Some(AgentStatusState::Working));

    // The next hook event takes the pane back.
    store.apply_hook(
        update("Stop", json!({}), pane, working_at + 100),
        working_at + 100,
    );
    let row = store.row(pane).expect("row");
    assert_eq!(row.origin, StatusOrigin::Hook);
    assert_eq!(row.state(), Some(AgentStatusState::Done));
}

#[test]
fn golden_osc_without_hooks_and_title_fallback() {
    let mut store = AgentStatusStore::new();
    let pane = "pane:6";
    // No hook row: OSC fills in.
    store.apply_program_status(
        pane,
        ProgramStatusEvent::Report(report(ProgramState::Working, None, Some("grok-build"))),
        100,
    );
    assert_eq!(store.row(pane).expect("row").agent_type(), "grok");
    store.apply_program_status(pane, ProgramStatusEvent::PromptStart, 200);
    assert!(store.row(pane).is_none());

    // Title-only pane: spinner working, idle title finishes after the quiet window.
    let title_pane = "pane:7";
    assert!(store.apply_title(title_pane, "\u{280b} claude: coding", Some("/w"), 1_000));
    assert_eq!(
        store.row(title_pane).expect("row").state(),
        Some(AgentStatusState::Working)
    );
    assert_eq!(
        store.row(title_pane).expect("row").origin,
        StatusOrigin::Title
    );
    assert!(store.apply_title(title_pane, "\u{2733} Claude Code", Some("/w"), 2_000));
    assert_eq!(
        store.row(title_pane).expect("row").state(),
        Some(AgentStatusState::Done)
    );
    store.tick(3_500);
    let notices = store.drain_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].transition, StatusTransition::TurnFinished);

    // A fresh hook row ignores conflicting title glyphs.
    let hook_pane = "pane:8";
    store.apply_hook(
        update("UserPromptSubmit", json!({"prompt": "x"}), hook_pane, 5_000),
        5_000,
    );
    assert!(!store.apply_title(hook_pane, "\u{270b} Gemini CLI", Some("/w"), 5_100));
    // Title was recorded but the hook still owns the state.
    assert_eq!(
        store.row(hook_pane).expect("row").origin,
        StatusOrigin::Hook
    );
    assert_eq!(
        store.row(hook_pane).expect("row").state(),
        Some(AgentStatusState::Working)
    );
}

#[test]
fn golden_process_fallback_and_clear() {
    let mut store = AgentStatusStore::new();
    let pane = "pane:9";
    assert!(store.apply_process(pane, Some(("claude", 42)), Some("/work/app"), 500));
    let row = store.row(pane).expect("row");
    assert_eq!(row.origin, StatusOrigin::Process);
    assert_eq!(row.state(), Some(AgentStatusState::Working));
    assert!(store.clear_pane(pane));
    assert!(store.row(pane).is_none());
    assert!(!store.clear_pane(pane));
}

#[test]
fn golden_session_boundaries_do_not_announce() {
    let mut store = AgentStatusStore::new();
    let pane = "pane:10";
    store.apply_hook(
        update(
            "SessionStart",
            json!({"session_id": "s9", "model": "opus"}),
            pane,
            100,
        ),
        100,
    );
    let row = store.row(pane).expect("row");
    assert_eq!(row.state(), Some(AgentStatusState::Done));
    assert_eq!(row.phase(), AgentPhase::Rest);
    store.tick(2_000);
    assert!(store.drain_notices().is_empty());

    store.apply_hook(
        update(
            "SessionEnd",
            json!({"reason": "prompt_input_exit"}),
            pane,
            3_000,
        ),
        3_000,
    );
    store.tick(5_000);
    assert!(store.drain_notices().is_empty());
}

#[test]
fn golden_restore_sweeps_dead_terminals() {
    let dir = temp_dir("persist");
    let path = dir.join("last-status.json");
    let mut store = AgentStatusStore::new();
    store.apply_hook(
        update(
            "UserPromptSubmit",
            json!({"prompt": "persist"}),
            "pane:1",
            100,
        ),
        100,
    );
    store.save_to(&path).expect("save");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let restored = AgentStatusStore::load_from(&path);
    assert_eq!(restored.len(), 1);
    assert!(restored[0].stale);
    let mut restored_store = AgentStatusStore::new();
    for row in restored {
        restored_store.upsert_restored(row);
    }
    assert_eq!(restored_store.sweep_stale(&["pane:2".to_owned()]), 1);
    assert!(restored_store.rows().next().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "lumen-agent-status-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one linear sequence of steps; splitting would hide the order"
)]
fn state_glue_feeds_sidebar_dashboard_attention_and_notifications() {
    let dir = temp_dir("glue");
    let mut state = State::new_with_data_dir(dir.clone());
    state.scene_workspaces();
    let rows: Vec<_> = state
        .workspace_list_view()
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .collect();
    let target = rows
        .iter()
        .find(|row| !row.active && !row.unread && !row.needs_you && row.marks.is_empty())
        .or_else(|| {
            rows.iter()
                .find(|row| !row.active && !row.needs_you && row.marks.is_empty())
        })
        .or_else(|| rows.iter().find(|row| !row.active))
        .expect("workspace row")
        .clone();
    let row_path = target.path.clone();
    let row_unread = |state: &State, path: &str| {
        state
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.path == path)
            .is_some_and(|row| row.unread)
    };
    let initial_unread = row_unread(&state, &row_path);

    let mut ingress_body = json!({
        "hook_event_name": "UserPromptSubmit",
        "prompt": "ship it",
        "cwd": row_path,
        "session_id": "sess-1"
    });
    let ingress = HookIngress {
        source: "claude".to_owned(),
        pane_key: "pane:77".to_owned(),
        body: ingress_body.clone(),
    };
    assert!(state.agent_status_apply_ingress(ingress, 1_000));
    assert_eq!(
        state.agent_status_workspace_dot(&row_path),
        Some(DotState::Working)
    );
    let updated = state
        .workspace_list_view()
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.path == row_path)
        .expect("row");
    assert!(
        updated
            .marks
            .iter()
            .any(|mark| mark.glyph == "claude" && mark.state == AgentMarkState::Working)
    );
    let card = state
        .dashboard_cards()
        .into_iter()
        .find(|card| card.path == row_path)
        .expect("card");
    assert_eq!(card.lane, crate::DashboardLane::Working);

    ingress_body["hook_event_name"] = json!("PermissionRequest");
    ingress_body["tool_name"] = json!("Bash");
    let ingress = HookIngress {
        source: "claude".to_owned(),
        pane_key: "pane:77".to_owned(),
        body: ingress_body.clone(),
    };
    assert!(state.agent_status_apply_ingress(ingress, 1_100));
    state.agent_status_tick_at(1_200);
    let updated = state
        .workspace_list_view()
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.path == row_path)
        .expect("row");
    assert!(updated.needs_you, "waiting agent marks the card Needs you");
    assert!(
        updated
            .marks
            .iter()
            .any(|mark| mark.state == AgentMarkState::Waiting)
    );
    let card = state
        .dashboard_cards()
        .into_iter()
        .find(|card| card.path == row_path)
        .expect("card");
    assert_eq!(card.lane, crate::DashboardLane::NeedsYou);
    assert!(
        state
            .attention_items()
            .iter()
            .any(|item| item.workspace.as_deref() == Some(row_path.as_str())),
        "status bar attention pill lists the waiting workspace"
    );
    assert!(state.inbox_attention());
    assert!(
        state
            .toasts()
            .iter()
            .any(|toast| toast.kind == ToastKind::Approval)
    );

    // Stop: the completion notice waits the 1500 ms quiet gate, then marks the workspace unread.
    ingress_body["hook_event_name"] = json!("Stop");
    ingress_body["last_assistant_message"] = json!("PR opened");
    let ingress = HookIngress {
        source: "claude".to_owned(),
        pane_key: "pane:77".to_owned(),
        body: ingress_body,
    };
    assert!(state.agent_status_apply_ingress(ingress, 2_000));
    state.agent_status_tick_at(3_000);
    assert_eq!(
        row_unread(&state, &row_path),
        initial_unread,
        "still inside the quiet gate"
    );
    state.agent_status_tick_at(3_600);
    assert!(
        row_unread(&state, &row_path),
        "finished elsewhere marks unread"
    );
    let updated = state
        .workspace_list_view()
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.path == row_path)
        .expect("row");
    assert!(
        updated
            .marks
            .iter()
            .any(|mark| mark.glyph == "claude" && mark.state == AgentMarkState::Done)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn state_loopback_server_accepts_fake_hook_payloads() {
    use std::io::{Read, Write};
    let dir = temp_dir("loopback");
    let mut state = State::headless_with_data_dir(dir.clone());
    state.agent_status_start_server().expect("server");
    let server = state.agent_status.server.as_ref().expect("server running");
    let port = server.port();
    let token = server.endpoint().token.clone();
    let body = json!({
        "hook_event_name": "UserPromptSubmit",
        "prompt": "hello over loopback",
        "cwd": "/tmp/loopback-project"
    })
    .to_string();
    let request = format!(
        "POST /hook/claude HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-Lumen-Agent-Hook-Token: {token}\r\nX-Lumen-Pane-Key: pane:1\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    assert!(response.starts_with("HTTP/1.1 200"));
    assert!(response.ends_with("{}"));
    state.agent_status_tick_at(5_000);
    let row = state
        .agent_status
        .store
        .row("pane:1")
        .expect("row after loopback hook");
    assert_eq!(row.state(), Some(AgentStatusState::Working));
    assert_eq!(row.payload.prompt.as_deref(), Some("hello over loopback"));
    assert_eq!(row.workspace.as_deref(), Some("/tmp/loopback-project"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn installers_work_through_state_consent_and_restore() {
    let dir = temp_dir("consent");
    let home = dir.join("home");
    std::fs::create_dir_all(&home).expect("home");
    let data = dir.join("data");
    let mut state = State::headless_with_data_dir(data);
    assert!(!state.agent_status_hooks_enabled());
    state.agent_status_request_hooks();
    assert!(
        state.agent_status.consent_pending,
        "first request asks for consent"
    );
    assert!(!state.agent_status_hooks_enabled());
    let statuses = state
        .agent_status_enable_hooks(Some(&home))
        .expect("enable");
    assert_eq!(statuses.len(), 23);
    assert!(state.agent_status_hooks_enabled());
    assert!(state.agent_status_hooks_consented());
    assert!(state.agent_status.port().is_some());
    assert!(home.join(".claude/settings.json").exists());
    assert!(home.join(".codex/config.toml").exists());
    let statuses = state.agent_status_disable_hooks(Some(&home));
    assert_eq!(statuses.len(), 23);
    assert!(!state.agent_status_hooks_enabled());
    assert!(state.agent_status.port().is_none());
    assert!(!home.join(".claude/settings.json").exists());
    let _ = std::fs::remove_dir_all(dir);
}
