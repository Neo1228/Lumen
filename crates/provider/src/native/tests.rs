use crate::native::approval::{check_tool_approval, execute_tool};
use crate::native::fs_tools::{ToolOutcome, content_hash};
use crate::types::{ApprovalDecision, ApprovalHook, HarnessMode};
use serde_json::json;
use std::fs;

fn temp_root(tag: &str) -> lumen_core::testutil::TestDir {
    lumen_core::testutil::TestDir::with_prefix("lumen-native-test", tag).canonical()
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
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    std::thread::spawn(move || {
        for (status, body) in replies {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut seen = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(read) = stream.read(&mut chunk) {
                if read == 0 {
                    break;
                }
                seen.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&seen);
                if let Some(split) = text.find("\r\n\r\n") {
                    let length = text[..split]
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if seen.len() >= split + 4 + length {
                        break;
                    }
                }
            }
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    Some(format!("http://127.0.0.1:{port}"))
}

/// Loopback server that records every request body (as JSON) and answers one reply per connection.
/// Each reply is plain JSON, so native and OpenAI-compatible callers that inspect content-type take
/// the non-stream path.
pub(crate) fn recording_stub_server(
    replies: Vec<(u16, String)>,
) -> Option<(String, std::sync::mpsc::Receiver<serde_json::Value>)> {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (status, body) in replies {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut seen = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut body_start = None;
            let mut length = 0usize;
            while let Ok(read) = stream.read(&mut chunk) {
                if read == 0 {
                    break;
                }
                seen.extend_from_slice(&chunk[..read]);
                if body_start.is_none()
                    && let Some(split) = seen.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let head = String::from_utf8_lossy(&seen[..split]).to_string();
                    length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    body_start = Some(split + 4);
                }
                if let Some(start) = body_start
                    && seen.len() >= start + length
                {
                    break;
                }
            }
            if let Some(start) = body_start
                && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&seen[start..])
            {
                let _ = tx.send(value);
            }
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    Some((format!("http://127.0.0.1:{port}"), rx))
}

#[cfg(unix)]
#[test]
fn large_command_output_does_not_stall_the_child() {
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
            model: "m".into(),
            effort: Effort::Medium,
            mode,
            cwd,
            system: String::new(),
            messages: Vec::new(),
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            approval: None,
            mcp_servers: Vec::new(),
            budget: Default::default(),
            agent_session: None,
            side: false,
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
        let agent = ureq::Agent::new_with_defaults();
        let mut lines = Vec::new();
        let result =
            super::super::agent_loop::send_native(&agent, &base, "k", &request, &mut |e| {
                lines.push(match e {
                    ChatEvent::Status(text) => format!("status:{text}"),
                    ChatEvent::Thought(text) => format!("thought:{text}"),
                    ChatEvent::Delta(text) => format!("delta:{text}"),
                    ChatEvent::Tool(tool) => format!("tool:{}:{}", tool.name, tool.status),
                    ChatEvent::Usage {
                        input_tokens,
                        output_tokens,
                        ..
                    } => format!("usage:{input_tokens}+{output_tokens}"),
                    ChatEvent::Compacted { .. } => "compacted".to_string(),
                    ChatEvent::FileChange(_) => "file_change".to_string(),
                    ChatEvent::ResponseHeaders(_) => "headers".to_string(),
                    ChatEvent::Done { text } => format!("done:{text}"),
                    ChatEvent::Error(text) => format!("error:{text}"),
                });
            });
        let _ = fs::remove_dir_all(&root);
        Some((result, lines))
    }

    #[test]
    fn empty_working_directory_fails_before_any_request() {
        let mut lines = Vec::new();
        let agent = ureq::Agent::new_with_defaults();
        let request = request(PathBuf::new(), HarnessMode::Build);
        let result = super::super::agent_loop::send_native(
            &agent,
            "http://127.0.0.1:9",
            "k",
            &request,
            &mut |e| {
                if let ChatEvent::Error(text) = e {
                    lines.push(text);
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
        let agent = ureq::Agent::new_with_defaults();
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
        assert_eq!(lines, ["delta:hello", "usage:10+5", "done:hello"]);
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
                "tool:list_dir:running",
                "tool:list_dir:done",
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
                "tool:list_dir:running",
                "tool:list_dir:done",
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
                "tool:list_dir:error",
                "tool:list_dir:error",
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
            ["tool:write_file:denied", "delta:planned", "done:planned"]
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
        let calls = |n: usize| {
            reply(
                "",
                vec![tool_call(&format!("c{n}"), "list_dir", "{}")],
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
}
