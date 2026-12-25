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
        budget: Default::default(),
        agent_session: None,
        side: false,
    }
}

#[test]
fn anthropic_tool_turn_keeps_the_assistants_own_text_in_history() {
    let cwd = temp_workspace("anth-history");
    let first = sse_response(&[
        json!({"type":"message_start","message":{"usage":{"input_tokens":1,"output_tokens":1}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"Let "}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"me look."}}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"list_dir","input":{}}}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}}),
        json!({"type":"message_stop"}),
    ]);
    let second = sse_response(&[
        json!({"type":"message_start","message":{"usage":{"input_tokens":1,"output_tokens":1}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"Done."}}),
        json!({"type":"message_stop"}),
    ]);
    let (base, rx) = start_server(vec![first, second]);
    let request = request_with_cwd(&cwd);
    crate::anthropic::send_anthropic_at(&agent(), &base, "sk-test", &request, &mut |_| {}).unwrap();
    let _ = rx.recv().unwrap();
    let body = rx.recv().unwrap().body;
    let history = body["messages"].as_array().unwrap();
    let assistant = history
        .iter()
        .find(|message| message["role"] == json!("assistant"))
        .unwrap();
    assert_eq!(assistant["content"][0]["text"], json!("Let me look."));
    let _ = std::fs::remove_dir_all(&cwd);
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
