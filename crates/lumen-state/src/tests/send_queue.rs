//! State tests: sending, queued prompts and draft handling.

use super::support::*;
use crate::chat::MAX_PENDING_PROMPTS;
use crate::plugins::*;
use crate::*;
use lumen_companion::cli_queue::CliRequest;
use std::fs;

#[test]
fn queued_text_is_a_prompt_never_a_command() {
    let dir = fresh_dir("queued-slash");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.models.provider = "missing-provider".into();
    state.models.model = "missing-model".into();
    let theme_before = state.app.theme_dark;
    assert_eq!(state.chat.approval_mode, ApprovalMode::Ask);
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
            &state.host.data_dir,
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
    assert_eq!(state.app.theme_dark, theme_before, "/theme ran");
    assert_eq!(
        state.chat.approval_mode,
        ApprovalMode::Ask,
        "/approvals auto ran"
    );
    assert!(!marker.exists(), "a shell line ran");
    assert!(
        state.chat.turn.queue.is_empty(),
        "every queued text was handled"
    );
    // Each text took the chat path (no model is configured here, so each one was refused there).
    let refused = state
        .active_session()
        .map(|session| {
            session
                .messages
                .iter()
                // Refused for want of a connection (CI) or of a selected model (a developer
                // machine with a key).
                .filter(|msg| {
                    msg.text.contains("No model selected")
                        || msg.text == lumen_i18n::tr("sidebar_home.connect.send_blocked")
                })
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
    let servers = plugin_mcp_servers(&state.ext.plugins);
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].name, "fixture-srv");
    assert_eq!(servers[0].command, "fixture-mcp");
    assert_eq!(servers[0].env.get("A").map(String::as_str), Some("B"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn failed_send_keeps_the_draft() {
    let (mut state, dir) = fresh_state("draft-kept");
    state.composer.draft = "explain the build".into();
    state.composer.caret_to_end();
    state.submit();
    assert!(!state.busy());
    assert_eq!(state.composer.draft, "explain the build");
    assert_eq!(state.composer.cursor, state.composer.draft.len());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pending_prompt_backlog_is_bounded_while_busy() {
    let (mut state, _dir) = fresh_state("prompt-cap");
    state.simulate_turn(None);
    for round in 0..3 {
        for n in 0..MAX_PENDING_PROMPTS {
            let _ = lumen_companion::cli_queue::enqueue(
                &state.host.data_dir,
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
    assert_eq!(state.chat.turn.queue.len(), MAX_PENDING_PROMPTS);
    assert_eq!(
        state.chat.turn.queue.back().map(|p| p.text.as_str()),
        Some("prompt 2-31"),
        "newest prompt survives"
    );
    assert!(state.status.contains("limit reached"), "{}", state.status);
    // Dropping the state flushes its saves: it must happen before the directory guard removes `dir`.
    drop(state);
}

#[test]
fn queued_checkpoint_sets_the_workspace_comment_and_status() {
    let dir = fresh_dir("queued-checkpoint");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let workspace = dir.join("checkout");
    fs::create_dir_all(&workspace).unwrap();
    let key = workspace.to_string_lossy().into_owned();
    for path in [key.clone(), dir.join("gone").to_string_lossy().into_owned()] {
        state.apply_cli_request(CliRequest::SetCheckpoint {
            workspace: path,
            comment: Some("fixing the redirect".to_owned()),
            status: Some(" In-Review! ".to_owned()),
        });
    }
    assert_eq!(
        state.ws.workspace_meta.len(),
        1,
        "a missing folder is ignored"
    );
    let meta = &state.ws.workspace_meta[&key];
    assert_eq!(meta.comment, "fixing the redirect");
    assert_eq!(meta.status, "in-review");
}

fn texts(state: &State, id: &str) -> Vec<String> {
    state
        .chats
        .sessions
        .iter()
        .find(|session| session.id == id)
        .map(|session| session.messages.iter().map(|m| m.text.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn a_queued_prompt_runs_in_its_own_session_and_folder() {
    let (mut state, dir, folders) = chat_state("queued-home");
    let first = state.ws.cwd.clone();
    let session = active_id(&state);
    state.simulate_turn(Some((state.active_index(), 0)));
    state.composer.draft = "follow up".into();
    assert!(state.queue_composer_draft());
    let other = dir.join("other");
    fs::create_dir_all(&other).expect("folder");
    state.set_workspace(&other);
    state.new_session();
    let looking_at = active_id(&state);
    state.end_simulated_turn();
    wait_for(&mut state, |s| !s.busy() && s.chat.turn.queue.is_empty());
    assert_eq!(folders.lock().expect("lock").as_slice(), [first]);
    assert!(texts(&state, &session).contains(&"follow up".to_owned()));
    assert_eq!(active_id(&state), looking_at, "the view did not jump");
    assert_eq!(
        state.ws.cwd,
        lumen_core::paths::canonicalize(&other).expect("folder")
    );
}

#[test]
fn stop_holds_the_queue_and_the_stopped_reply_can_be_retried() {
    let (mut state, _dir, folders) = chat_state("stop-holds");
    assert!(state.send_prompt_text("first"));
    state.composer.draft = "second".into();
    assert!(state.queue_composer_draft());
    state.stop();
    wait_for(&mut state, |s| s.ready_for_turn());
    for _ in 0..5 {
        state.tick();
    }
    assert_eq!(state.chat_queued_count(), 1, "the follow-up stays queued");
    assert!(state.can_retry_last_turn());
    assert!(state.send_queued_now(0));
    wait_for(&mut state, |s| !s.busy());
    assert_eq!(state.chat_queued_count(), 0);
    assert!(folders.lock().expect("lock").len() <= 2);
}

#[test]
fn a_queued_review_note_is_not_marked_sent_until_its_turn_starts() {
    let (mut state, _dir, _) = chat_state("queued-note");
    state.simulate_turn(Some((state.active_index(), 0)));
    let session = active_id(&state);
    assert!(state.queue_prompt("notes".into(), Some(session), vec![7]));
    assert!(state.note_queued(7));
    assert!(state.remove_queued(0));
    assert!(!state.note_queued(7));
}

#[test]
fn a_full_queue_refuses_instead_of_dropping_the_oldest() {
    let (mut state, _dir, _) = chat_state("queue-full");
    state.simulate_turn(Some((state.active_index(), 0)));
    let mut accepted = 0;
    while state.queue_prompt(format!("{accepted}"), None, Vec::new()) {
        accepted += 1;
    }
    assert_eq!(accepted, MAX_PENDING_PROMPTS);
    assert_eq!(
        state.chat.turn.queue.front().map(|p| p.text.as_str()),
        Some("0")
    );
}
