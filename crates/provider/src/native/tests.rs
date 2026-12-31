use crate::native::approval::{check_tool_approval, execute_tool};
use crate::native::fs_tools::{ToolOutcome, content_hash};
use crate::types::{ApprovalDecision, ApprovalHook, HarnessMode};
use serde_json::json;
use std::fs;

fn temp_root(tag: &str) -> lumen_common::testutil::TestDir {
    lumen_common::testutil::TestDir::with_prefix("lumen-native-test", tag).canonical()
}

#[test]
fn replace_and_search_tools_are_bounded_and_safe() {
    let root = temp_root("edit");
    let path = root.join("src/lib.rs");
    if fs::create_dir_all(root.join("src")).is_err()
        || fs::write(&path, "alpha\nbeta alpha\ngamma\n").is_err()
    {
        let _ = fs::remove_dir_all(&root);
        return;
    }
    let (_, status) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "replace_in_file",
        &json!({"path": "src/lib.rs", "old_text": "alpha", "new_text": "delta"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "denied");
    let (text, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "replace_in_file",
        &json!({"path": "src/lib.rs", "old_text": "alpha", "new_text": "delta"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");
    assert!(text.contains("matched 2 times"));
    let (_, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "replace_in_file",
        &json!({"path": "src/lib.rs", "old_text": "alpha", "new_text": "delta", "replace_all": true}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "done");
    assert_eq!(
        fs::read_to_string(&path).unwrap_or_default(),
        "delta\nbeta delta\ngamma\n"
    );
    let (found, status) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "search_files",
        &json!({"query": "DELTA", "ignore_case": true}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "done");
    assert!(found.contains("src/lib.rs:1:"), "found={found}");
    assert!(found.contains("src/lib.rs:2:"), "found={found}");
    let (_, status) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "search_files",
        &json!({"query": "x", "path": "../outside"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn hash_anchored_edits_and_approval_hook_enforce_optimistic_concurrency() {
    let root = temp_root("hash");
    let path = root.join("note.txt");
    let _ = fs::write(&path, "one\n");
    let first_hash = content_hash(b"one\n");
    let (out, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "file_hash",
        &json!({"path": "note.txt"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "done");
    assert!(out.contains(&first_hash), "out={out}");
    let (out, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "replace_in_file",
        &json!({"path": "note.txt", "old_text": "one", "new_text": "two", "expected_hash": "0000000000000000"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");
    assert!(out.contains("hash mismatch"), "out={out}");
    let (_, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "replace_in_file",
        &json!({"path": "note.txt", "old_text": "one", "new_text": "two", "expected_hash": first_hash}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "done");
    let (out, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "write_file",
        &json!({"path": "new.txt", "content": "x", "expected_hash": first_hash}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");
    assert!(out.contains("does not exist"), "out={out}");
    let deny: ApprovalHook = std::sync::Arc::new(|_| ApprovalDecision::Deny);
    let approve: ApprovalHook = std::sync::Arc::new(|_| ApprovalDecision::Approve);
    assert!(check_tool_approval(HarnessMode::Build, "write_file", "x", Some(&deny)).is_err());
    assert!(check_tool_approval(HarnessMode::Build, "write_file", "x", Some(&approve)).is_ok());
    assert!(check_tool_approval(HarnessMode::Full, "write_file", "x", Some(&deny)).is_ok());
    assert!(check_tool_approval(HarnessMode::Plan, "read_file", "x", Some(&deny)).is_ok());
    assert!(check_tool_approval(HarnessMode::Build, "read_file", "x", Some(&deny)).is_ok());
    let _ = fs::remove_dir_all(&root);
}

/// Serve `replies` (status, JSON body) one per connection on a loopback port.
pub(crate) fn stub_server(replies: Vec<(u16, String)>) -> Option<String> {
    Some(lumen_common::testutil::http::serve_replies(
        json_replies(replies),
        |_| {},
    ))
}

fn json_replies(replies: Vec<(u16, String)>) -> Vec<String> {
    replies
        .into_iter()
        .map(|(status, body)| {
            lumen_common::testutil::http::http_reply(
                &format!("{status} X"),
                "application/json",
                &[],
                &body,
            )
        })
        .collect()
}

/// Loopback server that records every request body (as JSON) and answers one reply per connection.
/// Each reply is plain JSON, so native and OpenAI-compatible callers that inspect content-type take
/// the non-stream path.
pub(crate) fn recording_stub_server(
    replies: Vec<(u16, String)>,
) -> Option<(String, std::sync::mpsc::Receiver<serde_json::Value>)> {
    let (tx, rx) = std::sync::mpsc::channel();
    let base = lumen_common::testutil::http::serve_replies(json_replies(replies), move |request| {
        let (_, body) = lumen_common::testutil::http::split_http_request(&request);
        if let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) {
            let _ = tx.send(value);
        }
    });
    Some((base, rx))
}

#[cfg(unix)]
#[test]
fn large_command_output_does_not_stall_the_child() {
    let _folders = lumen_common::scratch::ProcessFolders::hold();
    let result = crate::run_shell_bounded(
        &std::env::temp_dir(),
        "head -c 3000000 /dev/zero | tr '\\0' a",
        std::time::Duration::from_secs(60),
    );
    // A stalled child would run into the timeout and report no exit code.
    let (code, stdout, _) = result.unwrap_or_default();
    assert_eq!(code, Some(0));
    assert!(!stdout.is_empty());
}

mod send_native_loop {
    //! Characterisation of the native tool loop (`send_native`) against a stub chat endpoint: which
    //! events come out, in which order, for each way a turn can go.

    use super::{json, stub_server, temp_root};
    use crate::types::{ChatEvent, ChatRequest, Effort, HarnessMode, ProviderError};
    use serde_json::Value;
    use std::fs;
    use std::path::PathBuf;

    fn request(cwd: PathBuf, mode: HarnessMode) -> ChatRequest {
        ChatRequest {
            provider: "lumen-native".into(),
            effort: Effort::Medium,
            mode,
            cwd,
            ..ChatRequest::for_test()
        }
    }

    fn tool_call(id: &str, name: &str, arguments: &str) -> Value {
        json!({"id": id, "type": "function", "function": {"name": name, "arguments": arguments}})
    }

    fn reply(content: &str, calls: Vec<Value>, usage: Option<Value>) -> (u16, String) {
        let mut message = json!({"content": content});
        if !calls.is_empty() {
            message["tool_calls"] = Value::Array(calls);
        }
        let mut body = json!({"choices": [{"message": message}]});
        if let Some(usage) = usage {
            body["usage"] = usage;
        }
        (200, body.to_string())
    }

    /// Run the loop and return `(result, one short line per event)`.
    fn run(
        tag: &str,
        mode: HarnessMode,
        replies: Vec<(u16, String)>,
    ) -> Option<(Result<(), ProviderError>, Vec<String>)> {
        let root = temp_root(tag);
        let base = stub_server(replies)?;
        let request = request(root.to_path_buf(), mode);
        let agent = lumen_common::testutil::http_agent();
        let mut lines = Vec::new();
        let result =
            super::super::agent_loop::send_native(&agent, &base, "k", &request, &mut |e| {
                lines.push(match e {
                    ChatEvent::Status(text) => format!("status:{text}"),
                    ChatEvent::Thought(text) => format!("thought:{text}"),
                    ChatEvent::Delta(text) => format!("delta:{text}"),
                    ChatEvent::Tool(tool) => format!("tool:{}:{}", tool.name, tool.status),
                    ChatEvent::ToolRound(round) => format!("round:{}", round.calls.len()),
                    ChatEvent::Usage {
                        input_tokens,
                        output_tokens,
                        ..
                    } => format!("usage:{input_tokens}+{output_tokens}"),
                    ChatEvent::RoutedUsage { model, .. } => format!("routed:{model}"),
                    ChatEvent::Compacted { .. } => "compacted".to_string(),
                    ChatEvent::CacheWrite { .. } => "cache-write".to_string(),
                    ChatEvent::CacheBreak { cause, .. } => format!("cache:{}", cause.as_str()),
                    ChatEvent::FileChange(_) => "file_change".to_string(),
                    ChatEvent::ResponseHeaders(_) => "headers".to_string(),
                    ChatEvent::Done { text } => format!("done:{text}"),
                    ChatEvent::Error(text) => format!("error:{text}"),
                    ChatEvent::AutoApproved { by, .. } => format!("auto:{by}"),
                });
            });
        let _ = fs::remove_dir_all(&root);
        Some((result, lines))
    }

    #[test]
    fn a_turn_stopped_for_repeating_still_reports_its_round() {
        let calls = (0..8)
            .map(|i| tool_call(&format!("c{i}"), "list_dir", "{\"path\":\"missing\"}"))
            .collect();
        let Some((result, lines)) = run("repeat", HarnessMode::Plan, vec![reply("", calls, None)])
        else {
            return;
        };
        assert!(result.is_err());
        assert!(lines.contains(&"round:8".to_string()), "{lines:?}");
    }

    #[test]
    fn empty_working_directory_fails_before_any_request() {
        let mut lines = Vec::new();
        let agent = lumen_common::testutil::http_agent();
        let request = request(PathBuf::new(), HarnessMode::Build);
        let result = super::super::agent_loop::send_native(
            &agent,
            "http://127.0.0.1:9",
            "k",
            &request,
            &mut |e| {
                if let ChatEvent::Error(text) = e {
                    lines.push(text.message);
                }
            },
        );
        assert!(matches!(result, Err(ProviderError::Other(_))));
        assert_eq!(lines, ["working directory is empty"]);
    }

    #[test]
    fn a_subagent_stops_at_its_token_cap_and_hands_back_what_it_has() {
        let root = temp_root("sn-budget");
        let usage = json!({"prompt_tokens": 150, "completion_tokens": 60});
        let Some(base) = stub_server(vec![
            reply(
                "",
                vec![tool_call(
                    "t1",
                    "task",
                    r#"{"role":"scout","prompt":"look"}"#,
                )],
                None,
            ),
            // The subagent's only turn: over its cap, so it never gets a second one.
            reply(
                "half done",
                vec![tool_call("l1", "list_dir", r#"{"path":"."}"#)],
                Some(usage),
            ),
            reply("all done", vec![], None),
        ]) else {
            return;
        };
        let mut request = request(root.to_path_buf(), HarnessMode::Build);
        request.budget.subagent = 100;
        let agent = lumen_common::testutil::http_agent();
        let mut rows = Vec::new();
        let mut done = String::new();
        let result =
            super::super::agent_loop::send_native(&agent, &base, "k", &request, &mut |event| {
                match event {
                    ChatEvent::Tool(tool) => rows.push(tool),
                    ChatEvent::Done { text } => done = text,
                    _ => {}
                }
            });
        let _ = fs::remove_dir_all(&root);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(done, "all done");
        assert!(
            rows.iter()
                .any(|row| row.name == crate::SUBAGENT_BUDGET && row.detail == "100")
        );
        let task = rows
            .iter()
            .rfind(|row| row.name == "task")
            .map(|row| &row.result);
        assert!(task.is_some_and(|text| text.contains("half done") && text.contains("budget")));
    }

    #[test]
    fn plain_answer_streams_text_then_usage_then_done() {
        let usage = json!({"prompt_tokens": 10, "completion_tokens": 5});
        let Some((result, lines)) = run(
            "sn-plain",
            HarnessMode::Build,
            vec![reply("hello", vec![], Some(usage))],
        ) else {
            return;
        };
        assert!(result.is_ok());
        assert_eq!(
            lines,
            [
                "cache:first_request",
                "delta:hello",
                "usage:10+5",
                "done:hello"
            ]
        );
    }

    #[test]
    fn tool_turn_reports_running_then_done_and_sums_usage() {
        let usage = json!({"prompt_tokens": 3, "completion_tokens": 1});
        let Some((result, lines)) = run(
            "sn-tool",
            HarnessMode::Build,
            vec![
                reply(
                    "",
                    vec![tool_call("c1", "list_dir", "{\"path\":\".\"}")],
                    Some(usage.clone()),
                ),
                reply("all done", vec![], Some(usage)),
            ],
        ) else {
            return;
        };
        assert!(result.is_ok());
        assert_eq!(
            lines,
            [
                "cache:first_request",
                "tool:list_dir:running",
                "tool:list_dir:done",
                "round:1",
                "delta:all done",
                "usage:6+2",
                "done:all done"
            ]
        );
    }

    #[test]
    fn fenced_arguments_are_repaired_before_the_tool_runs() {
        let Some((result, lines)) = run(
            "sn-fenced",
            HarnessMode::Build,
            vec![
                reply(
                    "",
                    vec![tool_call(
                        "c1",
                        "list_dir",
                        "```json\n{\"path\":\".\"}\n```",
                    )],
                    None,
                ),
                reply("ok", vec![], None),
            ],
        ) else {
            return;
        };
        assert!(result.is_ok());
        assert_eq!(
            lines,
            [
                "cache:first_request",
                "tool:list_dir:running",
                "tool:list_dir:done",
                "round:1",
                "delta:ok",
                "done:ok"
            ]
        );
    }

    #[test]
    fn malformed_arguments_are_a_tool_error_and_the_loop_continues() {
        let Some((result, lines)) = run(
            "sn-badargs",
            HarnessMode::Build,
            vec![
                reply(
                    "",
                    vec![
                        tool_call("c1", "list_dir", "{not json"),
                        tool_call("c2", "list_dir", "[1]"),
                    ],
                    None,
                ),
                reply("ok", vec![], None),
            ],
        ) else {
            return;
        };
        assert!(result.is_ok());
        assert_eq!(
            lines,
            [
                "cache:first_request",
                "tool:list_dir:error",
                "tool:list_dir:error",
                "round:2",
                "delta:ok",
                "done:ok"
            ]
        );
    }

    #[test]
    fn plan_mode_denies_writes_without_running_them() {
        let Some((result, lines)) = run(
            "sn-plan",
            HarnessMode::Plan,
            vec![
                reply(
                    "",
                    vec![tool_call(
                        "c1",
                        "write_file",
                        "{\"path\":\"a.txt\",\"content\":\"x\"}",
                    )],
                    None,
                ),
                reply("planned", vec![], None),
            ],
        ) else {
            return;
        };
        assert!(result.is_ok());
        assert_eq!(
            lines,
            [
                "cache:first_request",
                "tool:write_file:denied",
                "round:1",
                "delta:planned",
                "done:planned"
            ]
        );
    }

    #[test]
    fn read_only_calls_in_one_turn_all_answer_in_order() {
        let calls = vec![
            tool_call("a", "list_dir", "{}"),
            tool_call("b", "read_file", "{\"path\":\"missing.txt\"}"),
        ];
        let Some((result, lines)) = run(
            "parallel-reads",
            HarnessMode::Build,
            vec![reply("", calls, None), reply("ok", Vec::new(), None)],
        ) else {
            return;
        };
        assert!(result.is_ok(), "{result:?}");
        let tools: Vec<&str> = lines
            .iter()
            .map(String::as_str)
            .filter(|line| line.starts_with("tool:"))
            .collect();
        assert_eq!(tools.len(), 4, "{tools:?}");
        assert!(tools[0].starts_with("tool:list_dir:"), "{tools:?}");
        assert!(tools[3].starts_with("tool:read_file:"), "{tools:?}");
    }

    #[test]
    fn tool_turn_limit_without_an_answer_is_an_api_error() {
        // A different call each turn: the same one over and over is stopped sooner.
        let calls = |n: usize| {
            let args = json!({"path": format!(".{}", "/.".repeat(n))}).to_string();
            reply(
                "",
                vec![tool_call(&format!("c{n}"), "list_dir", &args)],
                None,
            )
        };
        let Some((result, lines)) =
            run("sn-limit", HarnessMode::Build, (0..50).map(calls).collect())
        else {
            return;
        };
        let Err(ProviderError::Api(message)) = result else {
            panic!("expected the turn-limit error, got {result:?}");
        };
        assert_eq!(
            message,
            "agent reached the 50-turn limit without a final answer; send \"continue\" to let it keep going (LUMEN_NATIVE_MAX_TURNS raises the limit)"
        );
        assert_eq!(
            lines.last().map(String::as_str),
            Some(&*format!("error:API error: {message}"))
        );
    }

    #[test]
    fn a_failed_turn_still_reports_what_it_was_billed_before_the_error() {
        let usage = json!({"prompt_tokens": 40, "completion_tokens": 7});
        let replies = vec![
            reply("", vec![tool_call("c1", "list_dir", "{}")], Some(usage)),
            (500, "boom".to_string()),
        ];
        let Some((result, lines)) = run("sn-billed", HarnessMode::Build, replies) else {
            return;
        };
        assert!(result.is_err());
        let used = lines.iter().position(|line| line == "usage:40+7");
        assert_eq!(used, Some(lines.len() - 2), "{lines:?}");
        assert!(lines.last().is_some_and(|line| line.starts_with("error:")));
    }

    #[test]
    fn a_side_request_never_runs_the_tools_a_model_asks_for_anyway() {
        let root = temp_root("sn-side");
        let calls = vec![tool_call(
            "c1",
            "write_file",
            r#"{"path":"made.txt","content":"x"}"#,
        )];
        let Some(base) = stub_server(vec![reply("summary", calls, None)]) else {
            return;
        };
        let request = ChatRequest {
            side: true,
            ..request(root.to_path_buf(), HarnessMode::Full)
        };
        let agent = lumen_common::testutil::http_agent();
        let mut done = None;
        let result =
            super::super::agent_loop::send_native(&agent, &base, "k", &request, &mut |e| {
                if let ChatEvent::Done { text } = e {
                    done = Some(text);
                }
            });
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(done.as_deref(), Some("summary"));
        assert!(!root.join("made.txt").exists());
    }
}

#[test]
fn read_file_reads_a_shaken_text_back_and_nothing_else_by_that_name() {
    let root = temp_root("shake-read");
    // The store may sit under a folder that looks secret; its texts were already in the chat.
    crate::spill::set_root(&root.join(".ssh/shake"));
    let body = "one\ntwo\nthree\n";
    let id = crate::spill::put(body).expect("stored");
    let read = |args: serde_json::Value| execute_tool(&root, HarnessMode::Plan, "read_file", &args);
    match read(json!({"path": format!("shake:{id}")})) {
        ToolOutcome::Done(text) => assert_eq!(text, body),
        _ => panic!("the stored text was not read"),
    }
    match read(json!({"path": format!("shake:{id}"), "offset": 2, "limit": 1})) {
        ToolOutcome::Done(text) => assert!(text.contains("two") && !text.contains("three")),
        _ => panic!("the stored text was not read"),
    }
    for bad in [
        "shake:../../secret",
        "shake:0123456789abcdef0123456789abcdef",
    ] {
        assert!(
            matches!(read(json!({"path": bad})), ToolOutcome::Error(_)),
            "{bad}"
        );
    }
}

mod stream_recovery {
    use super::temp_root;
    use crate::types::{ChatEvent, ChatMessage, ChatRequest, HarnessMode, ProviderError, Role};
    use lumen_common::testutil::http;
    use serde_json::{Value, json};
    use std::sync::mpsc;

    fn sse(chunks: &[Value], done: bool) -> String {
        let mut body: String = chunks
            .iter()
            .map(|chunk| format!("data: {chunk}\n\n"))
            .collect();
        if done {
            body.push_str("data: [DONE]\n\n");
        }
        http::http_reply("200 OK", "text/event-stream", &[], &body)
    }

    fn said(text: &str, finish: Option<&str>) -> Value {
        json!({"choices": [{"delta": {"content": text}, "finish_reason": finish}]})
    }

    fn call(finish: &str) -> Value {
        json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "c1",
            "function": {"name": "list_dir", "arguments": "{\"path\":\".\"}"}}]},
            "finish_reason": finish}]})
    }

    fn run(replies: Vec<String>) -> (Result<(), ProviderError>, Vec<ChatEvent>, Vec<Value>) {
        let (tx, rx) = mpsc::channel();
        let base = http::serve_replies(replies, move |request| {
            let (_, body) = http::split_http_request(&request);
            let _ = tx.send(serde_json::from_slice::<Value>(body).unwrap_or_default());
        });
        let dir = temp_root("recovery");
        // No key rotation behind it: the loop retries its first request too.
        let request = ChatRequest {
            provider: "openai".into(),
            mode: HarnessMode::Full,
            cwd: dir.to_path_buf(),
            messages: vec![ChatMessage {
                role: Role::User,
                content: "go".into(),
                images: Vec::new(),
                rounds: Vec::new(),
            }],
            ..ChatRequest::for_test()
        };
        let agent = crate::http::new_agent(|config| {
            config.timeout_global(Some(std::time::Duration::from_secs(20)))
        });
        let mut events = Vec::new();
        let result =
            super::super::agent_loop::send_native(&agent, &base, "k", &request, &mut |e| {
                events.push(e);
            });
        (result, events, rx.try_iter().collect())
    }

    fn deltas(events: &[ChatEvent]) -> String {
        events
            .iter()
            .filter_map(|event| match event {
                ChatEvent::Delta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    fn ran(events: &[ChatEvent]) -> usize {
        events
            .iter()
            .filter(|event| matches!(event, ChatEvent::ToolRound(_)))
            .count()
    }

    #[test]
    fn a_rate_limit_and_a_reset_after_a_tool_repeat_only_the_request() {
        let limited = http::http_reply("429 Too Many Requests", "application/json", &[], "{}");
        let (result, events, requests) = run(vec![
            sse(&[call("tool_calls")], true),
            limited,
            // Closed without a byte: a reset.
            String::new(),
            sse(&[said("done", Some("stop"))], true),
        ]);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(requests.len(), 4);
        assert_eq!(ran(&events), 1);
        assert_eq!(deltas(&events), "done");
    }

    #[test]
    fn a_cut_stream_keeps_its_text_and_the_model_goes_on_from_it() {
        let (result, events, requests) = run(vec![
            sse(&[said("Hel", None)], false),
            sse(&[said("lo", Some("stop"))], true),
        ]);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(deltas(&events), "Hello");
        assert_eq!(
            requests[1]["messages"].as_array().map(|all| {
                all.iter()
                    .any(|m| m["role"] == "assistant" && m["content"] == "Hel")
            }),
            Some(true)
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ChatEvent::Done { text } if text == "Hello"))
        );
    }

    #[test]
    fn a_stream_that_is_cut_every_time_is_an_error_after_four_attempts() {
        let cut = sse(&[], false);
        let (result, _, requests) = run(vec![cut.clone(), cut.clone(), cut.clone(), cut]);
        assert!(
            matches!(result, Err(ProviderError::StreamRead(_))),
            "{result:?}"
        );
        assert_eq!(requests.len(), 4);
    }

    #[test]
    fn a_length_stop_continues_once_then_says_so_and_runs_no_cut_call() {
        let (result, events, requests) = run(vec![
            sse(&[said("a", None), call("length")], true),
            sse(&[said("b", None), call("length")], true),
        ]);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(requests.len(), 2);
        assert_eq!(ran(&events), 0);
        assert_eq!(deltas(&events), "ab");
        assert!(events.iter().any(|event| matches!(
            event,
            ChatEvent::Tool(row) if row.name == crate::wire::STOP_NOTICE_ROW
        )));
    }
}
