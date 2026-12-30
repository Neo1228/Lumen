//! Behaviour a GUI-launched, many-provider setup depends on.

use serde_json::json;

use crate::claude::{ClaudeParser, SUBAGENT_TEXT};
use crate::config::{normalize_ollama_host, provider_config_path_for, slash_command};
use crate::{ChatEvent, ChatMessage, Role, ToolActivity};

fn tools(lines: &[serde_json::Value]) -> (Vec<ToolActivity>, String, ClaudeParser) {
    let mut parser = ClaudeParser::new();
    parser.model = "subagent-window-model".to_string();
    let mut tools = Vec::new();
    let mut reply = String::new();
    for line in lines {
        parser.parse_line(&line.to_string(), &mut |event| match event {
            ChatEvent::Tool(tool) => tools.push(tool),
            ChatEvent::Delta(text) => reply.push_str(&text),
            _ => {}
        });
    }
    (tools, reply, parser)
}

#[test]
fn subagent_work_is_grouped_under_its_call_and_kept_out_of_the_reply() {
    let (tools, reply, parser) = tools(&[
        json!({"type": "assistant", "parent_tool_use_id": null, "message": {"id": "m1", "content": [
            {"type": "text", "text": "Delegating."},
            {"type": "tool_use", "id": "task1", "name": "Task",
             "input": {"description": "find the bug", "subagent_type": "Explore"}}]}}),
        json!({"type": "system", "subtype": "task_started", "task_id": "bg7", "tool_use_id": "task1"}),
        json!({"type": "stream_event", "parent_tool_use_id": "task1", "event":
            {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "leak"}}}),
        json!({"type": "assistant", "parent_tool_use_id": "task1", "message": {"id": "s1", "content": [
            {"type": "text", "text": "Looking around."}]}}),
        json!({"type": "assistant", "parent_tool_use_id": "task1", "message": {"id": "s1", "content": [
            {"type": "tool_use", "id": "read1", "name": "Read", "input": {"file_path": "a.rs"}}]}}),
        json!({"type": "user", "parent_tool_use_id": "task1", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "read1", "content": "fn main() {}"}]}}),
        json!({"type": "user", "parent_tool_use_id": null, "message": {"content": [
            {"type": "tool_result", "tool_use_id": "task1", "content": "the bug is in a.rs"}]}}),
    ]);
    assert_eq!(reply, "Delegating.");
    assert_eq!(parser.task_id("task1"), Some("bg7"));
    assert_eq!(tools[0].detail, "Explore: find the bug");
    let children: Vec<(&str, &str)> = tools
        .iter()
        .filter(|tool| tool.parent == "task1")
        .map(|tool| (tool.name.as_str(), tool.id.as_str()))
        .collect();
    assert_eq!(
        children,
        [
            (SUBAGENT_TEXT, "task1/text1"),
            ("Read", "read1"),
            ("Read", "read1"),
        ]
    );
    let report = tools.last().unwrap();
    assert_eq!(
        (
            report.id.as_str(),
            report.parent.as_str(),
            report.result.as_str()
        ),
        ("task1", "", "the bug is in a.rs")
    );
}

#[test]
fn the_window_of_the_model_that_did_the_work_is_remembered() {
    let _ = tools(&[
        json!({"type": "result", "subtype": "success", "result": "ok",
        "modelUsage": {
            "small": {"inputTokens": 5, "contextWindow": 200_000},
            "large": {"inputTokens": 9, "cacheReadInputTokens": 90, "contextWindow": 1_000_000}
        }}),
    ]);
    assert_eq!(
        crate::context_window("claude-cli", "subagent-window-model"),
        1_000_000
    );
}

#[test]
fn a_slash_command_is_told_from_a_path() {
    let ask = |content: &str| {
        let messages = [ChatMessage {
            role: Role::User,
            content: content.to_string(),
            images: Vec::new(),
            rounds: Vec::new(),
        }];
        slash_command(&messages).map(str::to_owned)
    };
    assert_eq!(ask("/review 12"), Some("/review 12".to_string()));
    assert_eq!(ask(" /plugin:fix "), Some("/plugin:fix".to_string()));
    assert_eq!(ask("/usr/lib is broken"), None);
    assert_eq!(ask("please /review"), None);
}

#[test]
fn ollama_host_takes_the_forms_the_ollama_cli_takes() {
    for (raw, base) in [
        ("gpu-box", "http://gpu-box:11434"),
        ("192.168.1.9:8000", "http://192.168.1.9:8000"),
        ("0.0.0.0", "http://127.0.0.1:11434"),
        (":9000", "http://127.0.0.1:9000"),
        ("https://ollama.internal/", "https://ollama.internal"),
    ] {
        assert_eq!(normalize_ollama_host(raw).as_deref(), Some(base), "{raw}");
    }
    assert_eq!(normalize_ollama_host("ftp://x"), None);
    assert_eq!(normalize_ollama_host("user@host"), None);
}

#[test]
fn settings_keys_are_read_without_an_environment_variable() {
    let data = std::path::Path::new("data");
    assert_eq!(
        provider_config_path_for(None, data),
        data.join("provider.json")
    );
    let explicit = std::path::PathBuf::from("elsewhere.json");
    assert_eq!(
        provider_config_path_for(Some(explicit.clone()), data),
        explicit
    );
}

#[test]
fn a_claude_subagent_is_stopped_once_at_its_token_cap() {
    let mut parser = ClaudeParser::new();
    parser.budget = 100;
    let message = |id: &str| {
        json!({"type": "assistant", "parent_tool_use_id": "task1", "message": {"id": id,
        "usage": {"input_tokens": 40, "cache_read_input_tokens": 9000, "output_tokens": 20},
        "content": []}})
        .to_string()
    };
    let mut rows = Vec::new();
    let mut capped = Vec::new();
    // The repeated id is the same message sent again for its next block.
    for id in ["a", "a", "b", "c"] {
        parser.parse_line(&message(id), &mut |event| {
            if let ChatEvent::Tool(tool) = event {
                rows.push(tool);
            }
        });
        capped.push(parser.take_over_budget());
    }
    let none = Vec::<String>::new();
    assert_eq!(
        capped,
        [none.clone(), none.clone(), vec!["task1".to_string()], none]
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, crate::SUBAGENT_BUDGET);
    assert_eq!(rows[0].parent, "task1");
}
