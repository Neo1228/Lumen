//! Agent context management: model budgets, auto-compaction with a fake provider, tool replay,
//! project memory files, cached-token accounting and the Context panel.

use std::sync::{Arc, Mutex};

use lumen_provider::{ChatEvent, ChatRequest, Role};

use super::support::*;
use crate::model::{COMPACT_MARKER, Msg, ToolNote};
use crate::*;

type Seen = Arc<Mutex<Vec<ChatRequest>>>;

fn capture_state(
    tag: &str,
    model: &str,
    respond: impl Fn(&ChatRequest, &mut dyn FnMut(ChatEvent)) + Send + Sync + 'static,
) -> (State, TestDir, Seen) {
    let (mut state, dir) = fresh_state(tag);
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let ok = state.add_fake_model("fake", model, move |request, emit| {
        if let Ok(mut list) = sink.lock() {
            list.push(request.clone());
        }
        respond(request, emit);
    });
    assert!(ok, "fake model installed");
    state.provider = "fake".into();
    state.model = model.into();
    (state, dir, seen)
}

fn completed(emit: &mut dyn FnMut(ChatEvent), text: &str) {
    emit(ChatEvent::Delta(text.to_string()));
    emit(ChatEvent::Done {
        text: text.to_string(),
    });
}

#[test]
fn auto_compaction_summarizes_old_turns_with_the_active_model_and_pins_the_summary() {
    let (mut state, _dir, seen) = capture_state("auto-compact", "fake-auto", |request, emit| {
        if request.system.contains("compact an earlier conversation") {
            emit(ChatEvent::Delta(
                "Summary: earlier work on the parser.".into(),
            ));
            emit(ChatEvent::Done {
                text: "Summary: earlier work on the parser.".into(),
            });
        } else {
            emit(ChatEvent::Delta("Final answer".into()));
            emit(ChatEvent::Done {
                text: "Final answer".into(),
            });
        }
    });
    state.new_session();
    if let Some(session) = state.active_session_mut() {
        for index in 0..30 {
            let body = format!("message {index} {}", "x".repeat(5_000));
            if index % 2 == 0 {
                session.messages.push(Msg::user(body));
            } else {
                session.messages.push(Msg::assistant(body));
            }
        }
    }
    state.draft = "summarize the latest state".into();
    state.submit();
    wait_for(&mut state, |s| {
        !s.busy()
            && s.active_session().is_some_and(|session| {
                session
                    .messages
                    .last()
                    .is_some_and(|msg| msg.text.contains("Final answer"))
            })
    });
    let requests = seen.lock().map(|list| list.clone()).unwrap_or_default();
    assert_eq!(requests.len(), 2, "one summary call then the real turn");
    assert!(
        requests[0]
            .system
            .contains("compact an earlier conversation"),
        "{}",
        requests[0].system
    );
    let summary_prompt = &requests[0].messages[0];
    assert_eq!(summary_prompt.role, Role::User);
    assert!(summary_prompt.content.contains("message 0"));
    let main = &requests[1];
    let summary_msg = main
        .messages
        .first()
        .expect("summary pinned before history");
    assert_eq!(summary_msg.role, Role::System);
    assert!(summary_msg.content.starts_with(COMPACT_MARKER));
    assert!(
        summary_msg
            .content
            .contains("Summary: earlier work on the parser.")
    );
    let session = state.active_session().expect("session");
    assert!(session.messages[0].text.starts_with(COMPACT_MARKER));
    assert!(
        session.messages[0]
            .text
            .contains("Summary: earlier work on the parser.")
    );
    assert!(
        session
            .messages
            .iter()
            .all(|msg| !msg.text.contains("Compacting "))
    );
    assert!(session.messages.len() < 30, "old turns were collapsed");
    assert!(
        session
            .messages
            .last()
            .is_some_and(|msg| msg.text.contains("Final answer"))
    );
    assert!(state.context_summary().compacted);
}

#[test]
fn manual_compact_uses_the_model_and_records_summary_usage() {
    let (mut state, _dir, seen) =
        capture_state("manual-compact", "fake-manual", |request, emit| {
            if request.system.contains("compact an earlier conversation") {
                emit(ChatEvent::Delta("Manual summary of the work.".into()));
                emit(ChatEvent::Done {
                    text: "Manual summary of the work.".into(),
                });
                emit(ChatEvent::Usage {
                    input_tokens: 1_000,
                    output_tokens: 100,
                    cached_input_tokens: 500,
                    cost_usd: 0.0,
                });
            } else {
                completed(emit, "unexpected turn");
            }
        });
    state.new_session();
    if let Some(session) = state.active_session_mut() {
        for index in 0..10 {
            session.messages.push(if index % 2 == 0 {
                Msg::user(format!("prompt {index}"))
            } else {
                Msg::assistant(format!("answer {index}"))
            });
        }
    }
    state.handle_command("/compact keep tests");
    wait_for(&mut state, |s| {
        s.active_session()
            .and_then(|session| session.messages.first())
            .is_some_and(|msg| msg.text.contains("Manual summary"))
    });
    let requests = seen.lock().map(|list| list.clone()).unwrap_or_default();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]
            .system
            .contains("compact an earlier conversation")
    );
    assert!(requests[0].messages[0].content.contains("keep tests"));
    let first = state.active_session().expect("session").messages[0].clone();
    assert!(first.text.starts_with(COMPACT_MARKER));
    assert!(first.text.contains("Manual summary of the work."));
    assert_eq!(first.tokens, 1_100);
    assert_eq!(first.cached_tokens, 500);
    assert!(state.active_session().expect("session").messages.len() < 10);
    assert!(!state.context.compacting);
}

#[test]
fn prior_tool_calls_and_bounded_results_are_replayed_to_the_model() {
    let (mut state, _dir, seen) = capture_state("tool-replay", "fake-tool", |_, emit| {
        completed(emit, "Second answer");
    });
    state.new_session();
    if let Some(session) = state.active_session_mut() {
        session.messages.push(Msg::user("read the file"));
        let mut assistant = Msg::assistant("I read it.");
        assistant.tools.push(ToolNote {
            name: "read_file".into(),
            detail: "src/big.rs".into(),
            status: "done".into(),
            result: "R".repeat(2_000),
        });
        session.messages.push(assistant);
    }
    state.draft = "next step".into();
    state.submit();
    wait_for(&mut state, |s| {
        !s.busy()
            && s.active_session().is_some_and(|session| {
                session
                    .messages
                    .last()
                    .is_some_and(|m| m.text.contains("Second answer"))
            })
    });
    let requests = seen.lock().map(|list| list.clone()).unwrap_or_default();
    assert_eq!(requests.len(), 1);
    let assistant = requests[0]
        .messages
        .iter()
        .find(|msg| msg.role == Role::Assistant)
        .expect("assistant history");
    assert!(assistant.content.contains("[Tool activity from this turn"));
    assert!(assistant.content.contains("read_file src/big.rs [done]"));
    assert!(assistant.content.contains("characters truncated"));
    assert!(assistant.content.len() < 2_000 + 500, "replay is bounded");
    let note = &state.active_session().expect("session").messages[1].tools[0];
    assert_eq!(note.result.chars().count(), 2_000);
}

#[test]
fn cached_tokens_are_priced_with_the_model_table_when_the_provider_omits_cost() {
    let (mut state, _dir, _seen) =
        capture_state("pricing", "deepseek/deepseek-v4.1-flash-eco", |_, emit| {
            emit(ChatEvent::Usage {
                input_tokens: 1_000_000,
                output_tokens: 1_000_000,
                cached_input_tokens: 500_000,
                cost_usd: 0.0,
            });
            completed(emit, "done");
        });
    state.draft = "price this".into();
    state.submit();
    wait_for(&mut state, |s| !s.busy());
    let cost = state.total_cost();
    // 0.5M uncached * 0.28 + 0.5M cached * 0.028 + 1M output * 0.42.
    assert!((cost - 0.574).abs() < 1e-9, "cost={cost}");
    assert_eq!(state.total_tokens(), 2_000_000);
    let msg = state
        .active_session()
        .and_then(|session| session.messages.last())
        .cloned()
        .expect("reply");
    assert_eq!(msg.cached_tokens, 500_000);
    state.handle_command("/usage");
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| msg.text.clone())
        .unwrap_or_default();
    assert!(last.contains("500000 cached"), "{last}");
    assert!(last.contains("128k"), "window in usage: {last}");
}

#[test]
fn context_panel_lists_memory_files_and_usage_indicator_tracks_window() {
    let (mut state, dir) = fresh_state("context-panel");
    let repo = dir.join("repo");
    let nested = repo.join("src");
    let _ = std::fs::create_dir_all(repo.join(".git"));
    let _ = std::fs::create_dir_all(&nested);
    let _ = std::fs::write(repo.join("LUMEN.md"), "# Root rule\nUse cargo test.\n");
    let _ = std::fs::write(nested.join("AGENTS.md"), "Nested rule: keep diffs small.\n");
    state.set_workspace(&nested);
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    let before = state.context_summary();
    assert_eq!(
        before.usage.window_tokens,
        lumen_provider::DEFAULT_CONTEXT_WINDOW
    );
    assert!(
        before.usage.output_reserve > 0 && before.usage.input_budget < before.usage.window_tokens
    );
    let displays: Vec<&str> = before
        .memory_files
        .iter()
        .map(|f| f.display.as_str())
        .collect();
    assert_eq!(displays, ["LUMEN.md", "src/AGENTS.md"]);
    assert!(before.memory_tokens > 0);
    assert!(before.usage.label().contains(" / "));

    if let Some(session) = state.active_session_mut() {
        session.messages.push(Msg::user("x".repeat(4_000)));
        session.messages.push(Msg::assistant("reply ".repeat(100)));
    }
    let after = state.context_summary();
    assert!(after.usage.used_tokens > before.usage.used_tokens);
    assert!(after.history_tokens > 0);

    state.handle_command("/context");
    assert_eq!(state.picker().kind, PickerKind::Context);
    let rows = state.context_panel_rows();
    assert!(rows.iter().any(|row| row.key == "context.used"));
    assert!(
        rows.iter()
            .any(|row| row.key == "context.memory.0" && row.value.contains("LUMEN.md"))
    );
    assert!(
        rows.iter()
            .any(|row| row.key == "context.memory.1" && row.value.contains("src/AGENTS.md"))
    );
    let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
    assert!(keys.contains(&"context.model"));
    let context_rows = state.context_panel_rows();
    assert!(context_rows.iter().any(|row| row.key == "context.usage"));
}

#[test]
fn context_marker_windowing_never_drops_the_pinned_summary() {
    let mut state = State::new_with_data_dir(fresh_dir("ctx-pin").join("data"));
    state.new_session();
    if let Some(session) = state.active_session_mut() {
        session
            .messages
            .push(Msg::system(format!("{COMPACT_MARKER}\nkept summary")));
        for index in 0..20 {
            session
                .messages
                .push(Msg::user(format!("turn {index} {}", "y".repeat(200))));
            session
                .messages
                .push(Msg::assistant(format!("reply {index} {}", "z".repeat(200))));
        }
    }
    let context = chat_context::build_context_for_model(
        &state.active_session().expect("session").messages,
        200,
        "deepseek/test",
        "deepseek/deepseek-v4.1-flash-eco",
    );
    assert_eq!(context.history.first().map(|m| m.role), Some(Role::System));
    assert!(context.history[0].content.contains("kept summary"));
    assert!(context.omitted > 0);
    assert!(context.used_tokens > 0);
}

#[test]
fn parent_memory_files_are_bounded_and_symlinks_are_ignored() {
    let dir = fresh_dir("ctx-memory-parent");
    let repo = dir.join("repo");
    let nested = repo.join("a").join("b");
    let _ = std::fs::create_dir_all(repo.join(".git"));
    let _ = std::fs::create_dir_all(&nested);
    let _ = std::fs::write(repo.join("LUMEN.md"), "ROOT-LUMEN\n");
    let _ = std::fs::write(repo.join("a").join("CLAUDE.md"), "MID-CLAUDE\n");
    let _ = std::fs::write(nested.join("AGENTS.md"), "NESTED-AGENTS\n");
    let outside = fresh_dir("ctx-memory-outside");
    let _ = std::fs::write(outside.join("secret.md"), "OUTSIDE-SECRET\n");
    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink(outside.join("secret.md"), nested.join("LUMEN.md"));
    let files = chat_context::load_memory_files(&nested);
    let displays: Vec<&str> = files.iter().map(|f| f.display.as_str()).collect();
    assert_eq!(displays, ["LUMEN.md", "a/CLAUDE.md", "a/b/AGENTS.md"]);
    let prompt = chat_context::compose_system_prompt("base", &nested);
    assert!(prompt.contains("ROOT-LUMEN"));
    assert!(prompt.contains("MID-CLAUDE"));
    assert!(prompt.contains("NESTED-AGENTS"));
    assert!(!prompt.contains("OUTSIDE-SECRET"));

    // Outside a repository only the workspace itself is read.
    let lonely = fresh_dir("ctx-memory-lonely");
    let _ = std::fs::write(dir.join("LUMEN.md"), "PARENT-OUTSIDE-REPO");
    let _ = std::fs::write(lonely.join("LUMEN.md"), "LOCAL-ONLY");
    let files = chat_context::load_memory_files(&lonely);
    assert_eq!(files.len(), 1);
    assert!(files[0].text.contains("LOCAL-ONLY"));
}
