//! Loopback fake-server tests for the direct Anthropic Messages and Gemini generateContent adapters.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::{Value, json};

use crate::{
    ChatEvent, ChatMessage, ChatRequest, Effort, HarnessMode, ImageAttachment, Role,
    attachment_from_bytes, base64_encode,
};

struct Captured {
    head: String,
    body: Value,
}

fn start_server(replies: Vec<(String, String)>) -> (String, std::sync::mpsc::Receiver<Captured>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (content_type, payload) in replies {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
            let mut raw = Vec::new();
            let mut chunk = [0u8; 8192];
            let header_end = loop {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break None,
                    Ok(n) => {
                        raw.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            break Some(pos + 4);
                        }
                    }
                }
            };
            let Some(header_end) = header_end else {
                continue;
            };
            let head = String::from_utf8_lossy(&raw[..header_end]).into_owned();
            let content_length = head
                .lines()
                .find_map(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            while raw.len() < header_end + content_length {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => raw.extend_from_slice(&chunk[..n]),
                }
            }
            let body_bytes = raw
                .get(header_end..header_end + content_length)
                .unwrap_or(&[]);
            let body = serde_json::from_slice::<Value>(body_bytes).unwrap_or(Value::Null);
            let _ = tx.send(Captured { head, body });
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{port}"), rx)
}

fn sse_response(events: &[Value]) -> (String, String) {
    let mut body = String::new();
    for event in events {
        body.push_str("data: ");
        body.push_str(&event.to_string());
        body.push_str("\n\n");
    }
    ("text/event-stream".to_string(), body)
}

fn request_with_cwd(cwd: &std::path::Path) -> ChatRequest {
    ChatRequest {
        provider: "anthropic".into(),
        model: "claude-sonnet-4-5".into(),
        effort: Effort::High,
        mode: HarnessMode::Build,
        cwd: cwd.to_path_buf(),
        system: "Be brief.".into(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "What is in this image?".into(),
            images: vec![small_image()],
        }],
        cancel: Arc::new(AtomicBool::new(false)),
        approval: None,
        mcp_servers: Vec::new(),
        agent_session: None,
    }
}

fn small_image() -> ImageAttachment {
    attachment_from_bytes("shot.png", b"\x89PNG\r\n\x1a\npixels").unwrap()
}

fn temp_workspace(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "lumen-direct-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn agent() -> ureq::Agent {
    crate::http::new_agent(|config| config.timeout_global(Some(Duration::from_secs(10))))
}

#[test]
fn anthropic_streams_text_with_images_cache_control_and_thinking() {
    let cwd = temp_workspace("anth-text");
    let reply = sse_response(&[
        json!({"type":"message_start","message":{"usage":{"input_tokens":12,"cache_read_input_tokens":4,"output_tokens":1}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"pondering"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hello "}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"vision"}}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":5}}),
        json!({"type":"message_stop"}),
    ]);
    let (base, rx) = start_server(vec![reply]);
    let request = request_with_cwd(&cwd);
    let mut events = Vec::new();
    let result =
        crate::anthropic::send_anthropic_at(&agent(), &base, "sk-test", &request, &mut |e| {
            events.push(e)
        });
    result.unwrap();
    assert!(
        events.contains(&ChatEvent::Thought("pondering".into())),
        "{events:?}"
    );
    assert!(events.contains(&ChatEvent::Delta("Hello ".into())));
    assert!(events.contains(&ChatEvent::Delta("vision".into())));
    assert!(events.contains(&ChatEvent::Usage {
        input_tokens: 16,
        output_tokens: 5,
        cached_input_tokens: 4,
        cost_usd: 0.0
    }));
    assert_eq!(
        events.last(),
        Some(&ChatEvent::Done {
            text: "Hello vision".into()
        })
    );

    let captured = rx.recv().unwrap();
    assert!(
        captured.head.contains("x-api-key: sk-test"),
        "{}",
        captured.head
    );
    assert!(
        captured.head.contains("anthropic-version: 2023-06-01"),
        "{}",
        captured.head
    );
    assert!(
        captured.head.starts_with("POST /v1/messages "),
        "{}",
        captured.head
    );
    let body = captured.body;
    assert_eq!(body["stream"], json!(true));
    assert_eq!(body["thinking"]["type"], json!("enabled"));
    assert_eq!(body["thinking"]["budget_tokens"], json!(4096));
    assert!(body["max_tokens"].as_u64().unwrap_or(0) > 4096);
    assert_eq!(
        body["system"][0]["cache_control"]["type"],
        json!("ephemeral")
    );
    let content = body["messages"][0]["content"].as_array().unwrap();
    let image = content
        .iter()
        .find(|block| block["type"] == json!("image"))
        .unwrap();
    assert_eq!(image["source"]["type"], json!("base64"));
    assert_eq!(image["source"]["media_type"], json!("image/png"));
    assert_eq!(
        image["source"]["data"],
        json!(base64_encode(b"\x89PNG\r\n\x1a\npixels"))
    );
    let tools = body["tools"].as_array().unwrap();
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"web_fetch"), "{names:?}");
    assert!(names.contains(&"todo"), "{names:?}");
    assert_eq!(
        tools.last().unwrap()["cache_control"]["type"],
        json!("ephemeral")
    );
    assert!(content.last().unwrap()["cache_control"].is_object());
    let _ = std::fs::remove_dir_all(&cwd);
}

#[test]
fn anthropic_tool_use_runs_the_todo_tool_and_returns_the_final_answer() {
    let cwd = temp_workspace("anth-tool");
    let first = sse_response(&[
        json!({"type":"message_start","message":{"usage":{"input_tokens":20,"output_tokens":1}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"plan it"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig-123"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"todo","input":{}}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"todos\":[{\"content\":\"Inspect\""}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":",\"status\":\"in_progress\"}]}"}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":8}}),
        json!({"type":"message_stop"}),
    ]);
    let second = sse_response(&[
        json!({"type":"message_start","message":{"usage":{"input_tokens":30,"output_tokens":1}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Plan saved."}}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4}}),
        json!({"type":"message_stop"}),
    ]);
    let (base, rx) = start_server(vec![first, second]);
    let mut request = request_with_cwd(&cwd);
    request.messages[0].images.clear();
    request.messages[0].content = "Make a plan".into();
    let mut events = Vec::new();
    let result =
        crate::anthropic::send_anthropic_at(&agent(), &base, "sk-test", &request, &mut |e| {
            events.push(e)
        });
    result.unwrap();
    assert!(events.contains(&ChatEvent::Thought("plan it".into())));
    assert!(events.iter().any(|event| matches!(
        event,
        ChatEvent::Tool(tool) if tool.name == "todo" && tool.status == lumen_common::ToolStatus::Done
    )));
    assert_eq!(
        events.last(),
        Some(&ChatEvent::Done {
            text: "Plan saved.".into()
        })
    );
    assert!(events.contains(&ChatEvent::Usage {
        input_tokens: 50,
        output_tokens: 12,
        cached_input_tokens: 0,
        cost_usd: 0.0
    }));
    let saved = crate::todo::read_todos(&cwd);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].content, "Inspect");

    let _first_request = rx.recv().unwrap();
    let second_request = rx.recv().unwrap();
    let messages = second_request.body["messages"].as_array().unwrap();
    let assistant = messages
        .iter()
        .find(|message| message["role"] == json!("assistant"))
        .unwrap();
    let blocks = assistant["content"].as_array().unwrap();
    assert!(blocks.iter().any(|block| block["type"] == json!("thinking")
        && block["signature"] == json!("sig-123")
        && block["thinking"] == json!("plan it")));
    assert!(blocks.iter().any(|block| block["type"] == json!("tool_use")
        && block["id"] == json!("toolu_1")
        && block["input"]["todos"][0]["content"] == json!("Inspect")));
    let tool_result = messages
        .iter()
        .find(|message| {
            message["content"].as_array().is_some_and(|blocks| {
                blocks
                    .iter()
                    .any(|block| block["type"] == json!("tool_result"))
            })
        })
        .unwrap();
    let result_block = tool_result["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["tool_use_id"] == json!("toolu_1"))
        .unwrap();
    assert!(
        result_block["content"]
            .as_str()
            .unwrap_or("")
            .contains("Todo list saved")
    );
    let _ = std::fs::remove_dir_all(&cwd);
}

#[test]
fn anthropic_error_event_is_reported() {
    let cwd = temp_workspace("anth-err");
    let reply = sse_response(&[json!({
        "type":"error","error":{"type":"overloaded_error","message":"try later"}
    })]);
    let (base, _rx) = start_server(vec![reply]);
    let request = request_with_cwd(&cwd);
    let mut events = Vec::new();
    let result = crate::anthropic::send_anthropic_at(&agent(), &base, "k", &request, &mut |e| {
        events.push(e)
    });
    let err = result.unwrap_err();
    assert!(err.to_string().contains("try later"), "{err}");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ChatEvent::Error(_)))
    );
    let _ = std::fs::remove_dir_all(&cwd);
}

fn gemini_chunk(parts: Value, usage: Option<Value>) -> Value {
    let mut chunk = json!({"candidates": [{"content": {"role": "model", "parts": parts}}]});
    if let Some(usage) = usage {
        chunk["usageMetadata"] = usage;
    }
    chunk
}

#[test]
fn gemini_streams_text_with_images_and_tool_declarations() {
    let cwd = temp_workspace("gemini-text");
    let reply = sse_response(&[
        gemini_chunk(
            json!([{"text": "thinking...", "thought": true}, {"text": "Hi there"}]),
            None,
        ),
        gemini_chunk(
            json!([]),
            Some(json!({"promptTokenCount": 9, "candidatesTokenCount": 4})),
        ),
    ]);
    let (base, rx) = start_server(vec![reply]);
    let mut request = request_with_cwd(&cwd);
    request.provider = "gemini".into();
    request.model = "gemini-2.5-pro".into();
    let mut events = Vec::new();
    let result = crate::gemini::send_gemini_at(&agent(), &base, "gem-key", &request, &mut |e| {
        events.push(e)
    });
    result.unwrap();
    assert!(
        events.contains(&ChatEvent::Thought("thinking...".into())),
        "{events:?}"
    );
    assert!(events.contains(&ChatEvent::Delta("Hi there".into())));
    assert!(events.contains(&ChatEvent::Usage {
        input_tokens: 9,
        output_tokens: 4,
        cached_input_tokens: 0,
        cost_usd: 0.0
    }));
    assert_eq!(
        events.last(),
        Some(&ChatEvent::Done {
            text: "Hi there".into()
        })
    );

    let captured = rx.recv().unwrap();
    assert!(
        captured
            .head
            .starts_with("POST /v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse "),
        "{}",
        captured.head
    );
    assert!(
        captured.head.contains("x-goog-api-key: gem-key"),
        "{}",
        captured.head
    );
    let body = captured.body;
    assert_eq!(
        body["systemInstruction"]["parts"][0]["text"],
        json!("Be brief.")
    );
    let parts = body["contents"][0]["parts"].as_array().unwrap();
    assert!(
        parts
            .iter()
            .any(|part| part["inlineData"]["mimeType"] == json!("image/png"))
    );
    let declarations = body["tools"][0]["functionDeclarations"].as_array().unwrap();
    let names: Vec<&str> = declarations
        .iter()
        .filter_map(|decl| decl["name"].as_str())
        .collect();
    assert!(names.contains(&"web_fetch"), "{names:?}");
    assert!(names.contains(&"todo"), "{names:?}");
    let _ = std::fs::remove_dir_all(&cwd);
}

#[test]
fn gemini_function_call_loop_runs_todo_and_sends_function_response() {
    let cwd = temp_workspace("gemini-tool");
    let first = sse_response(&[gemini_chunk(
        json!([{"functionCall": {"name": "todo", "args": {"todos": [{"content": "Ship", "status": "completed"}]}}}]),
        Some(json!({"promptTokenCount": 11, "candidatesTokenCount": 2})),
    )]);
    let second = sse_response(&[gemini_chunk(
        json!([{"text": "All done."}]),
        Some(json!({"promptTokenCount": 20, "candidatesTokenCount": 3})),
    )]);
    let (base, rx) = start_server(vec![first, second]);
    let mut request = request_with_cwd(&cwd);
    request.provider = "gemini".into();
    request.model = "gemini-2.5-flash".into();
    request.messages[0].images.clear();
    request.messages[0].content = "Finish it".into();
    let mut events = Vec::new();
    let result = crate::gemini::send_gemini_at(&agent(), &base, "gem-key", &request, &mut |e| {
        events.push(e)
    });
    result.unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        ChatEvent::Tool(tool) if tool.name == "todo" && tool.status == lumen_common::ToolStatus::Done
    )));
    assert_eq!(
        events.last(),
        Some(&ChatEvent::Done {
            text: "All done.".into()
        })
    );
    assert_eq!(crate::todo::read_todos(&cwd).len(), 1);

    let _first = rx.recv().unwrap();
    let second_request = rx.recv().unwrap();
    let contents = second_request.body["contents"].as_array().unwrap();
    assert_eq!(contents.last().unwrap()["role"], json!("user"));
    let response_part = &contents.last().unwrap()["parts"][0]["functionResponse"];
    assert_eq!(response_part["name"], json!("todo"));
    assert!(
        response_part["response"]["result"]
            .as_str()
            .unwrap_or("")
            .contains("Todo list saved")
    );
    let _ = std::fs::remove_dir_all(&cwd);
}
