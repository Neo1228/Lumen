use crate::native::approval::{
    check_tool_approval, execute_tool, plan_denial_detail, plan_denied, requires_approval,
};
use crate::native::defs::{tool_definitions, tool_summary};
use crate::native::fs_tools::{ToolOutcome, content_hash};
use crate::types::{ApprovalDecision, ApprovalHook, HarnessMode};
use serde_json::json;
use std::fs;

fn temp_root(tag: &str) -> lumen_core::testutil::TestDir {
    lumen_core::testutil::TestDir::with_prefix("lumen-native-test", tag).canonical()
}

#[test]
fn tool_sandbox_plan_build_full() {
    let root = temp_root("mode");
    let write_args = json!({"path": "notes.txt", "content": "hello"});

    // Plan denies writes and commands.
    let (text, status) = match execute_tool(&root, HarnessMode::Plan, "write_file", &write_args) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "denied");
    assert!(text.contains("Plan"));
    assert!(!root.join("notes.txt").exists());

    let (_, status) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "run_command",
        &json!({"command": "echo hi"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "denied");

    // Build writes and reads inside the workspace.
    let (_, status) = match execute_tool(&root, HarnessMode::Build, "write_file", &write_args) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "done");
    assert_eq!(
        fs::read_to_string(root.join("notes.txt")).unwrap_or_default(),
        "hello"
    );

    let (content, status) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "read_file",
        &json!({"path": "notes.txt"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "done");
    assert_eq!(content, "hello");

    let (listing, status) =
        match execute_tool(&root, HarnessMode::Build, "list_dir", &json!({"path": "."})) {
            ToolOutcome::Done(t) => (t, "done"),
            ToolOutcome::Denied(t) => (t, "denied"),
            ToolOutcome::Error(t) => (t, "error"),
        };
    assert_eq!(status, "done");
    assert!(listing.contains("notes.txt"));

    // Build rejects escaping paths.
    let (_, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "read_file",
        &json!({"path": "../outside.txt"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");

    // Command execution returns output and exit code.
    let (output, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "run_command",
        &json!({"command": "echo out; echo err >&2; exit 3"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");
    assert!(output.contains("exit code: 3"));
    assert!(output.contains("out"));
    assert!(output.contains("err"));

    // Unknown tool errors cleanly.
    let (_, status) = match execute_tool(&root, HarnessMode::Full, "bogus", &json!({})) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");

    let _ = fs::remove_dir_all(&root);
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

#[test]
fn mcp_tool_policy_and_dispatch_helpers() {
    assert!(crate::mcp::is_mcp_tool_name("mcp__srv__tool"));
    assert!(requires_approval("mcp__srv__tool"));
    assert!(plan_denied(HarnessMode::Plan, "mcp__srv__tool"));
    assert!(!plan_denied(HarnessMode::Build, "mcp__srv__tool"));
    assert!(!plan_denied(HarnessMode::Full, "mcp__srv__tool"));
    assert!(!requires_approval("read_file"));

    let denial = plan_denial_detail("mcp__docs__search");
    assert!(denial.contains("Plan"), "denial={denial}");
    assert!(denial.contains("MCP"), "denial={denial}");
    assert!(denial.contains("docs"), "denial={denial}");
    assert!(denial.contains("search"), "denial={denial}");
    let fallback = plan_denial_detail("mcp__broken");
    assert!(fallback.contains("MCP"), "fallback={fallback}");
    let builtin = plan_denial_detail("write_file");
    assert!(builtin.contains("only list_dir"), "builtin={builtin}");

    let deny: ApprovalHook = std::sync::Arc::new(|_| ApprovalDecision::Deny);
    let approve: ApprovalHook = std::sync::Arc::new(|_| ApprovalDecision::Approve);
    assert!(check_tool_approval(HarnessMode::Build, "mcp__srv__tool", "x", Some(&deny)).is_err());
    assert!(check_tool_approval(HarnessMode::Build, "mcp__srv__tool", "x", Some(&approve)).is_ok());
    assert!(check_tool_approval(HarnessMode::Full, "mcp__srv__tool", "x", Some(&deny)).is_ok());
    let summary = tool_summary("mcp__srv__tool", &json!({"query": "abc"}));
    assert!(summary.contains("mcp__srv__tool"));
    assert!(summary.contains("abc"));
    let empty_summary = tool_summary("mcp__srv__tool", &json!({}));
    assert_eq!(empty_summary, "mcp__srv__tool");

    let defs = tool_definitions(&[json!({
        "type": "function",
        "function": {"name": "mcp__srv__tool", "parameters": {"type": "object"}}
    })]);
    let list = defs.as_array().cloned().unwrap_or_default();
    assert!(list.len() >= 8);
    assert!(
        list.iter()
            .any(|def| def.pointer("/function/name") == Some(&json!("mcp__srv__tool")))
    );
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

#[test]
fn text_from_separate_tool_turns_is_split_by_a_paragraph_break() {
    use crate::types::{ChatEvent, ChatRequest, Effort};
    let root = temp_root("turns");
    let first = json!({"choices": [{"message": {
        "content": "writing file",
        "tool_calls": [{"id": "c1", "type": "function",
            "function": {"name": "list_dir", "arguments": "{\"path\":\".\"}"}}]
    }}]});
    let second = json!({"choices": [{"message": {"content": "Echo: done"}}]});
    let Some(base) = stub_server(vec![(200, first.to_string()), (200, second.to_string())]) else {
        return;
    };
    let request = ChatRequest {
        provider: "lumen-native".into(),
        model: "m".into(),
        effort: Effort::Medium,
        mode: HarnessMode::Build,
        cwd: root.to_path_buf(),
        system: String::new(),
        messages: Vec::new(),
        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        approval: None,
        mcp_servers: Vec::new(),
        agent_session: None,
    };
    let agent = ureq::Agent::new_with_defaults();
    let mut events = Vec::new();
    let result = super::agent_loop::send_native(&agent, &base, "k", &request, &mut |e| {
        events.push(e);
    });
    assert!(result.is_ok(), "{result:?}");
    let streamed: String = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Delta(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(streamed, "writing file\n\nEcho: done");
    let _ = fs::remove_dir_all(&root);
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
            agent_session: None,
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
    fn tool_turn_limit_without_an_answer_is_an_api_error() {
        let calls = |n: usize| {
            reply(
                "",
                vec![tool_call(&format!("c{n}"), "list_dir", "{}")],
                None,
            )
        };
        let Some((result, lines)) =
            run("sn-limit", HarnessMode::Build, (0..6).map(calls).collect())
        else {
            return;
        };
        let Err(ProviderError::Api(message)) = result else {
            panic!("expected the turn-limit error, got {result:?}");
        };
        assert_eq!(
            message,
            "agent reached the 6-turn limit without a final answer; send \"continue\" to let it keep going (LUMEN_NATIVE_MAX_TURNS raises the limit)"
        );
        assert_eq!(
            lines.last().map(String::as_str),
            Some(&*format!("error:API error: {message}"))
        );
    }

    #[test]
    fn tool_turn_limit_with_earlier_text_finishes_with_that_text() {
        let calls = |n: usize| {
            reply(
                &format!("step {n}"),
                vec![tool_call(&format!("c{n}"), "list_dir", "{}")],
                None,
            )
        };
        let Some((result, lines)) = run(
            "sn-limit-text",
            HarnessMode::Build,
            (0..6).map(calls).collect(),
        ) else {
            return;
        };
        assert!(result.is_ok());
        assert_eq!(lines.last().map(String::as_str), Some("done:step 5"));
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("status:Paused after 6 tool turns")),
            "the stop is announced, not silent: {lines:?}"
        );
        assert!(lines.contains(&"delta:\n\nstep 1".to_owned()));
    }

    #[test]
    fn server_error_is_reported_once() {
        let Some((result, lines)) = run(
            "sn-http",
            HarnessMode::Build,
            vec![(500, json!({"error": {"message": "boom"}}).to_string())],
        ) else {
            return;
        };
        assert!(result.is_err());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("error:"), "{lines:?}");
    }

    #[test]
    fn response_without_a_message_is_a_parse_error() {
        let Some((result, lines)) = run(
            "sn-nomsg",
            HarnessMode::Build,
            vec![(200, json!({"choices": []}).to_string())],
        ) else {
            return;
        };
        assert!(matches!(result, Err(ProviderError::Parse(_))));
        assert!(
            lines[0].contains("response missing choices[0].message"),
            "{lines:?}"
        );
    }
}

#[test]
fn the_turn_cap_is_configurable_within_bounds() {
    use super::agent_loop::{DEFAULT_MAX_TURNS, parse_max_turns};
    assert_eq!(parse_max_turns(None), DEFAULT_MAX_TURNS);
    assert_eq!(parse_max_turns(Some(" 25 ")), 25);
    assert_eq!(parse_max_turns(Some("1")), 1);
    assert_eq!(parse_max_turns(Some("200")), 200);
    for bad in ["0", "201", "-3", "many", ""] {
        assert_eq!(parse_max_turns(Some(bad)), DEFAULT_MAX_TURNS, "{bad}");
    }
}

#[test]
fn ranged_read_file_returns_numbered_lines_with_offset_and_limit() {
    let root = temp_root("read-range");
    let body: String = (1..=10).map(|n| format!("line{n}\n")).collect();
    let _ = fs::write(root.join("notes.txt"), body);
    let (out, status) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "read_file",
        &json!({"path": "notes.txt", "offset": 3, "limit": 2}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "done");
    assert!(out.contains("    3| line3\n"), "out={out}");
    assert!(out.contains("    4| line4\n"), "out={out}");
    assert!(!out.contains("line2"), "out={out}");
    assert!(!out.contains("line5"), "out={out}");
    assert!(out.contains("truncated"), "out={out}");
    let (out, status) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "read_file",
        &json!({"path": "notes.txt", "offset": 99}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "done");
    assert!(out.contains("no content from line 99"), "out={out}");
    let (out, status) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "read_file",
        &json!({"path": "notes.txt", "offset": 0}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");
    assert!(out.contains("at least 1"), "out={out}");
}

#[cfg(unix)]
#[test]
fn glob_matches_patterns_without_following_links_or_build_dirs() {
    let root = temp_root("glob");
    let outside = temp_root("glob-outside");
    for dir in ["src/nested", "target", "docs"] {
        let _ = fs::create_dir_all(root.join(dir));
    }
    for file in [
        "src/a.rs",
        "src/nested/b.rs",
        "src/a.txt",
        "README.md",
        "docs/guide.md",
        "target/generated.rs",
        ".hidden.rs",
    ] {
        let _ = fs::write(root.join(file), "x");
    }
    let _ = fs::write(outside.join("secret.rs"), "secret");
    let _ = std::os::unix::fs::symlink(&outside, root.join("linked"));
    let (paths, status) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "glob",
        &json!({"pattern": "**/*.rs"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "done", "{paths}");
    let lines: Vec<&str> = paths.lines().collect();
    assert_eq!(lines, ["src/a.rs", "src/nested/b.rs"], "{paths}");
    let (paths, _) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "glob",
        &json!({"pattern": "docs/*.md"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(paths, "docs/guide.md");
    let (paths, _) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "glob",
        &json!({"pattern": "*.md"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(paths, "README.md");
    let (hidden, _) = match execute_tool(
        &root,
        HarnessMode::Plan,
        "glob",
        &json!({"pattern": ".*.rs"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(hidden, ".hidden.rs");
    let (_, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "glob",
        &json!({"pattern": "*.rs", "path": "../"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");
}

#[test]
fn native_requests_send_effort_and_task_delegates_to_a_nested_agent() {
    use crate::types::{ChatEvent, ChatRequest, Effort};
    let root = temp_root("task");
    let task_call = json!({"choices": [{"message": {
        "content": "",
        "tool_calls": [{"id": "t1", "type": "function",
            "function": {"name": "task", "arguments": "{\"role\":\"scout\",\"prompt\":\"list files\"}"}}]
    }}], "usage": {"prompt_tokens": 2, "completion_tokens": 1}});
    let nested = json!({"choices": [{"message": {"content": "nested report"}}],
        "usage": {"prompt_tokens": 5, "completion_tokens": 3}});
    let outer_final = json!({"choices": [{"message": {"content": "final answer"}}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1}});
    let Some((base, bodies)) = recording_stub_server(vec![
        (200, task_call.to_string()),
        (200, nested.to_string()),
        (200, outer_final.to_string()),
    ]) else {
        return;
    };
    let request = ChatRequest {
        provider: "lumen-native".into(),
        model: "m".into(),
        effort: Effort::High,
        mode: HarnessMode::Build,
        cwd: root.to_path_buf(),
        system: String::new(),
        messages: Vec::new(),
        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        approval: None,
        mcp_servers: Vec::new(),
        agent_session: None,
    };
    let agent = ureq::Agent::new_with_defaults();
    let mut events = Vec::new();
    let result = crate::native::agent_loop::send_native(&agent, &base, "k", &request, &mut |e| {
        events.push(e);
    });
    assert!(result.is_ok(), "{result:?}");
    let recorded: Vec<serde_json::Value> = bodies.try_iter().collect();
    assert_eq!(recorded.len(), 3, "outer, nested, outer");
    assert_eq!(recorded[0]["reasoning_effort"], json!("high"));
    let has_task = |body: &serde_json::Value| {
        body["tools"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(|t| t["function"]["name"] == "task"))
    };
    assert!(has_task(&recorded[0]));
    assert!(!has_task(&recorded[1]), "subagents cannot delegate again");
    assert_eq!(recorded[1]["messages"][1]["content"], json!("list files"));
    assert_eq!(
        recorded[1]["messages"][0]["role"],
        json!("system"),
        "subagent gets its own role prompt"
    );
    assert!(events.iter().any(
        |e| matches!(e, ChatEvent::Tool(t) if t.name == "task" && t.status == lumen_common::ToolStatus::Done)
    ));
    assert!(events.iter().any(|e| matches!(
        e,
        ChatEvent::Usage {
            input_tokens: 5,
            output_tokens: 3,
            ..
        }
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        ChatEvent::Done { text } if text == "final answer"
    )));
}
