//! State tests: sending, queued prompts and draft handling.

use std::fs;
use std::time::{Duration, Instant};

use super::support::*;
use crate::chat::*;
use crate::plugins::*;
use crate::*;
use lumen_companion::cli_queue::CliRequest;
use lumen_input::KeyInput;

#[test]
fn queued_text_is_a_prompt_never_a_command() {
    let dir = fresh_dir("queued-slash");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    let theme_before = state.theme_dark;
    assert_eq!(state.approval_mode, ApprovalMode::Ask);
    // Another process (the CLI, a script, a phone) must not drive the app's own commands:
    // `/approvals auto` would switch off the tool prompts, `/run` would execute a shell line.
    let marker = dir.join("pwned");
    for text in [
        "/theme".to_owned(),
        "/approvals auto".to_owned(),
        format!("/run touch {}", marker.display()),
        format!("!touch {}", marker.display()),
    ] {
        lumen_companion::cli_queue::enqueue(
            &state.data_dir,
            CliRequest::SendPrompt {
                text,
                workspace: None,
                session: None,
            },
        )
        .unwrap();
        state.force_queue_poll();
        state.tick();
    }
    assert_eq!(state.theme_dark, theme_before, "/theme ran");
    assert_eq!(
        state.approval_mode,
        ApprovalMode::Ask,
        "/approvals auto ran"
    );
    assert!(!marker.exists(), "a shell line ran");
    assert!(state.turn.queue.is_empty(), "every queued text was handled");
    // Each text took the chat path (no model is configured here, so each one was refused there).
    let refused = state
        .active_session()
        .map(|session| {
            session
                .messages
                .iter()
                .filter(|msg| msg.text.contains("No model selected"))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(refused, 4);
}

#[test]
fn trusted_plugin_mcp_server_is_forwarded_to_chat_request() {
    let dir = fresh_dir("plugin-mcp");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let plugin_dir = workspace.join(".lumen/plugins/fixture");
    let _ = fs::create_dir_all(&plugin_dir);
    let _ = fs::write(
        plugin_dir.join("lumen-plugin.json"),
        r#"{"name":"fixture","version":"1.0.0","permissions":["mcp"],"mcp":[{"name":"fixture-srv","command":"fixture-mcp","args":["--stdio"],"env":{"A":"B"}}]}"#,
    );
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    state.set_workspace(&workspace);
    settle(&mut state); // the workspace's plugins are read off the UI thread
    state.toggle_plugin_trusted("fixture");
    settle(&mut state);
    let servers = plugin_mcp_servers(&state.plugins);
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].name, "fixture-srv");
    assert_eq!(servers[0].command, "fixture-mcp");
    assert_eq!(servers[0].env.get("A").map(String::as_str), Some("B"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn live_opengateway_chat_roundtrip() {
    let dir = fresh_dir("live");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.select_model("opengateway", "deepseek/deepseek-v4.1-flash-eco");
    state.draft = "Reply with exactly OK".into();
    state.submit();
    let started = Instant::now();
    while state.busy() && started.elapsed() < Duration::from_secs(45) {
        state.tick();
        std::thread::sleep(Duration::from_millis(40));
    }
    state.tick();
    assert!(
        !state.busy(),
        "request did not finish; status={}",
        state.status
    );
    let last = state
        .active_session()
        .and_then(|s| s.messages.last())
        .map(|m| m.text.clone())
        .unwrap_or_default();
    assert!(last.contains("OK"), "response: {last}");
    assert!(state.total_tokens > 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn failed_send_keeps_the_draft() {
    let (mut state, dir) = fresh_state("draft-kept");
    state.draft = "explain the build".into();
    state.cursor = state.draft.len();
    state.submit();
    assert!(!state.busy());
    assert_eq!(state.draft, "explain the build");
    assert_eq!(state.cursor, state.draft.len());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pending_prompt_backlog_is_bounded_while_busy() {
    let (mut state, _dir) = fresh_state("prompt-cap");
    state.simulate_turn(None);
    for round in 0..3 {
        for n in 0..MAX_PENDING_PROMPTS {
            let _ = lumen_companion::cli_queue::enqueue(
                &state.data_dir,
                CliRequest::SendPrompt {
                    text: format!("prompt {round}-{n}"),
                    workspace: None,
                    session: None,
                },
            );
        }
        state.force_queue_poll();
        state.tick();
    }
    assert_eq!(state.turn.queue.len(), MAX_PENDING_PROMPTS);
    assert_eq!(
        state.turn.queue.back().map(|p| p.text.as_str()),
        Some("prompt 2-31"),
        "newest prompt survives"
    );
    assert!(state.status.contains("limit reached"), "{}", state.status);
    // Dropping the state flushes its saves: it must happen before the directory guard removes `dir`.
    drop(state);
}

#[test]
fn send_with_unavailable_model_reports_error_and_stop_is_safe_when_idle() {
    let (mut state, _dir) = fresh_state("flow-send");
    state.draft = "hello".into();
    state.cursor = state.draft.len();
    state.handle_key(KeyInput::Enter);
    state.settle_background_jobs(CEILING);
    assert!(!state.busy(), "a failed send must not leave the turn busy");
    state.handle_command("/stop");
    assert!(!state.busy());
    state.stop();
    assert!(!state.busy());
}

#[test]
fn external_queues_are_polled_at_a_throttled_rate_not_every_tick() {
    let (mut state, dir) = fresh_state("queue-throttle");
    state.store.clock.freeze();
    let data_dir = state.data_dir.clone();
    let _ = fs::create_dir_all(&data_dir);
    let queue = lumen_companion::cli_queue::queue_path(&data_dir);
    let file = dir.join("workspace").join("a.txt");
    let _ = fs::write(&file, "hi");
    let request = || CliRequest::OpenFile {
        path: file.to_string_lossy().into_owned(),
    };
    lumen_companion::cli_queue::enqueue(&data_dir, request()).expect("enqueue first");
    state.tick();
    assert!(!queue.exists(), "first tick drains the queue");
    lumen_companion::cli_queue::enqueue(&data_dir, request()).expect("enqueue second");
    for _ in 0..20 {
        state.tick();
    }
    assert!(
        queue.exists(),
        "ticks inside the poll interval must not touch the queue file"
    );
    state.store.clock.advance(Duration::from_millis(749));
    state.tick();
    assert!(queue.exists(), "still inside the interval");
    state.store.clock.advance(Duration::from_millis(1));
    state.tick();
    assert!(!queue.exists(), "next poll after the interval drains it");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalid_workspace_queue_request_reports_status() {
    let dir = fresh_dir("queue-bad-workspace");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let missing = dir.join("does-not-exist");
    lumen_companion::cli_queue::enqueue(
        &state.data_dir,
        CliRequest::OpenWorkspace {
            path: missing.to_string_lossy().into_owned(),
        },
    )
    .unwrap();
    state.tick();
    assert!(
        state.status.contains("Workspace not found"),
        "{}",
        state.status
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn headless_polling_toggle_leaves_desktop_queue_untouched() {
    let dir = fresh_dir("headless-poll");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_external_polling(false);
    lumen_companion::cli_queue::enqueue(
        &state.data_dir,
        CliRequest::OpenWorkspace {
            path: state.cwd.to_string_lossy().into_owned(),
        },
    )
    .unwrap();
    state.tick();
    assert_eq!(
        lumen_companion::cli_queue::take_all(&state.data_dir).len(),
        1
    );
    let _ = fs::remove_dir_all(&dir);
}
