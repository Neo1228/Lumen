use crate::ToolActivity;
use crate::sse::{SseChunk, StreamFault};
use crate::{ChatEvent, claude, codex};
use lumen_common::ToolStatus;

#[test]
fn openai_sse_line_parsing() {
    let delta = super::sse::parse_sse_line(r#"data: {"choices":[{"delta":{"content":"hello"}}]}"#);
    assert_eq!(delta.delta.as_deref(), Some("hello"));
    assert!(delta.thought.is_none());
    assert!(!delta.done);

    let thought = super::sse::parse_sse_line(
        r#"data: {"choices":[{"delta":{"reasoning_content":"thinking"}}]}"#,
    );
    assert_eq!(thought.thought.as_deref(), Some("thinking"));

    let thought2 =
        super::sse::parse_sse_line(r#"data: {"choices":[{"delta":{"reasoning":"alt"}}]}"#);
    assert_eq!(thought2.thought.as_deref(), Some("alt"));

    let usage = super::sse::parse_sse_line(
        r#"data: {"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":7,"cost":0.0025}}"#,
    );
    assert!(
        matches!(usage.usage, Some(u) if u.input_tokens == 12 && u.output_tokens == 7 && (u.cost_usd - 0.0025).abs() < 1e-9)
    );

    let done = super::sse::parse_sse_line("data: [DONE]");
    assert!(done.done);

    let err = super::sse::parse_sse_line(r#"data: {"error":{"message":"bad key"}}"#);
    assert_eq!(
        err.error,
        Some(StreamFault {
            message: "bad key".into(),
            status: None
        })
    );

    let ignored = super::sse::parse_sse_line(": keepalive");
    assert_eq!(ignored, SseChunk::default());
    assert_eq!(super::sse::parse_sse_line("event: message").delta, None);
}

#[test]
fn codex_event_parsing() {
    let mut parser = codex::CodexParser::new();
    let mut events: Vec<ChatEvent> = Vec::new();
    let lines = [
        r#"{"type":"thread.started","thread_id":"abc"}"#,
        r#"{"type":"turn.started"}"#,
        r#"{"type":"item.completed","item":{"id":"w","type":"error","message":"deprecated feature warning"}}"#,
        r#"{"type":"item.completed","item":{"id":"1","type":"reasoning","text":"weighing options"}}"#,
        r#"{"type":"item.started","item":{"id":"2","type":"command_execution","command":"ls -la","status":"in_progress"}}"#,
        r#"{"type":"item.completed","item":{"id":"2","type":"command_execution","command":"ls -la","status":"completed","exit_code":0}}"#,
        r#"{"type":"item.completed","item":{"id":"3","type":"agent_message","text":"All "}}"#,
        r#"{"type":"item.completed","item":{"id":"4","type":"agent_message","text":"done."}}"#,
        r#"{"type":"turn.completed","usage":{"input_tokens":100,"output_tokens":20}}"#,
        r#"{"type":"something.unknown"}"#,
    ];
    for line in lines {
        parser.parse_line(line, &mut |event| events.push(event));
    }
    assert_eq!(
        parser.text, "All \n\ndone.",
        "separate agent messages are separate paragraphs"
    );
    assert!(!parser.saw_error);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Thought(t) if t == "weighing options"))
    );
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Tool(t) if t.name == "shell" && t.detail == "ls -la" && t.status == ToolStatus::Running)));
    assert!(events.iter().any(
        |e| matches!(e, ChatEvent::Tool(t) if t.name == "shell" && t.status == ToolStatus::Done)
    ));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Delta(d) if d == "\n\ndone."))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        ChatEvent::Usage {
            input_tokens: 100,
            output_tokens: 20,
            ..
        }
    )));

    let mut failed = codex::CodexParser::new();
    let mut err_events = Vec::new();
    failed.parse_line(
        r#"{"type":"error","message":"quota exhausted"}"#,
        &mut |event| err_events.push(event),
    );
    failed.parse_line(
        r#"{"type":"turn.failed","error":{"message":"quota exhausted"}}"#,
        &mut |event| err_events.push(event),
    );
    assert!(failed.saw_error);
    assert_eq!(
        err_events
            .iter()
            .filter(|e| matches!(e, ChatEvent::Error(m) if m == "quota exhausted"))
            .count(),
        1
    );
}

#[test]
fn claude_event_stream_parsing() {
    let mut parser = claude::ClaudeParser::new();
    let mut events: Vec<ChatEvent> = Vec::new();
    let lines = [
        r#"{"type":"system","subtype":"init","session_id":"s1"}"#,
        r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello "}}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"world"}}}"#,
        r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"Hello world"}]}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"Read","input":{"file":"a.rs"}}}}"#,
        r#"{"type":"assistant","message":{"id":"m2","content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file":"a.rs"}}]}}"#,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"file text","is_error":false}]}}"#,
        r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#,
        r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello world","total_cost_usd":0.0125,"usage":{"input_tokens":30,"output_tokens":9}}"#,
    ];
    for line in lines {
        parser.parse_line(line, &mut |event| events.push(event));
    }
    let deltas: Vec<&String> = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::Delta(d) => Some(d),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, vec![&"Hello ".to_string(), &"world".to_string()]);
    let tool_events: Vec<&ToolActivity> = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::Tool(t) => Some(t),
            _ => None,
        })
        .collect();
    assert!(
        tool_events
            .iter()
            .any(|t| t.name == "Read" && t.status == ToolStatus::Running)
    );
    assert!(
        tool_events
            .iter()
            .any(|t| t.name == "Read" && t.status == ToolStatus::Done && t.detail == "file text")
    );
    assert_eq!(
        tool_events
            .iter()
            .filter(|t| t.status == ToolStatus::Running && t.name == "Read")
            .count(),
        1
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Status(s) if s.contains("allowed")))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        ChatEvent::Usage { input_tokens: 30, output_tokens: 9, cost_usd, .. } if (*cost_usd - 0.0125).abs() < 1e-9
    )));
    assert!(matches!(events.last(), Some(ChatEvent::Done { text }) if text == "Hello world"));
    assert!(parser.done_emitted);
    assert!(!parser.saw_error);
}

#[test]
fn claude_result_errors_and_limits() {
    let mut parser = claude::ClaudeParser::new();
    let mut events = Vec::new();
    parser.parse_line(
        r#"{"type":"assistant","message":{"id":"m1","model":"<synthetic>","content":[{"type":"text","text":"You've hit your weekly limit · resets 10pm"}]}}"#,
        &mut |event| events.push(event),
    );
    assert!(parser.saw_error);
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Error(_))));

    let mut parser = claude::ClaudeParser::new();
    let mut events = Vec::new();
    parser.parse_line(
        r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"rate limit reached"}"#,
        &mut |event| events.push(event),
    );
    assert!(parser.saw_error);
    assert!(parser.done_emitted);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Error(m) if m.contains("rate limit")))
    );
    assert!(!events.iter().any(|e| matches!(e, ChatEvent::Done { .. })));

    let mut parser = claude::ClaudeParser::new();
    let mut events = Vec::new();
    parser.parse_line(
        r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","terminal_reason":"api_error"}"#,
        &mut |event| events.push(event),
    );
    assert!(parser.saw_error);
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Error(_))));
}

#[test]
fn claude_successful_answer_mentioning_rate_limits_is_not_an_error() {
    let mut parser = claude::ClaudeParser::new();
    let mut events = Vec::new();
    parser.parse_line(
        r#"{"type":"result","subtype":"success","is_error":false,"result":"I explained the rate limit handling.","usage":{"input_tokens":4,"output_tokens":6}}"#,
        &mut |event| events.push(event),
    );
    assert!(!parser.saw_error, "a normal answer was marked failed");
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Done { .. })));
    assert!(!events.iter().any(|e| matches!(e, ChatEvent::Error(_))));
}

#[test]
fn codex_file_changes_and_mcp_calls_become_tool_activity() {
    let mut parser = codex::CodexParser::new();
    let mut events: Vec<ChatEvent> = Vec::new();
    for line in [
        r#"{"type":"item.started","item":{"id":"a","type":"mcp_tool_call","server":"files","tool":"read","status":"in_progress"}}"#,
        r#"{"type":"item.completed","item":{"id":"a","type":"mcp_tool_call","server":"files","tool":"read","status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"id":"b","type":"file_change","status":"completed","changes":[{"path":"src/a.rs","kind":"update"},{"path":"b.txt","kind":"add"}]}}"#,
        r#"{"type":"item.completed","item":{"id":"c","type":"file_change","status":"failed","changes":[]}}"#,
    ] {
        parser.parse_line(line, &mut |event| events.push(event));
    }
    let tools: Vec<(String, String, ToolStatus)> = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Tool(tool) => Some((tool.name.clone(), tool.detail.clone(), tool.status)),
            _ => None,
        })
        .collect();
    assert_eq!(
        tools,
        vec![
            (
                "mcp__files__read".to_string(),
                "files/read".to_string(),
                ToolStatus::Running
            ),
            (
                "mcp__files__read".to_string(),
                "files/read".to_string(),
                ToolStatus::Done
            ),
            (
                "file_change".to_string(),
                "update src/a.rs, add b.txt".to_string(),
                ToolStatus::Done
            ),
            ("file_change".to_string(), String::new(), ToolStatus::Error),
        ]
    );
}
