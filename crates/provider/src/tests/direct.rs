//! Loopback fake-server tests for the direct Anthropic Messages and Gemini generateContent adapters.

use std::time::Duration;

use serde_json::{Value, json};

use crate::{
    ChatEvent, ChatMessage, ChatRequest, HarnessMode, ImageAttachment, Role, attachment_from_bytes,
    base64_encode,
};

struct Captured {
    head: String,
    body: Value,
}

fn start_server(replies: Vec<(String, String)>) -> (String, std::sync::mpsc::Receiver<Captured>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let replies = replies
        .into_iter()
        .map(|(content_type, payload)| {
            lumen_common::testutil::http::http_reply("200 OK", &content_type, &[], &payload)
        })
        .collect();
    let base = lumen_common::testutil::http::serve_replies(replies, move |request| {
        let (head, body) = lumen_common::testutil::http::split_http_request(&request);
        let body = serde_json::from_slice(body).unwrap_or(Value::Null);
        let _ = tx.send(Captured { head, body });
    });
    (base, rx)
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
        mode: HarnessMode::Build,
        cwd: cwd.to_path_buf(),
        system: "Be brief.".into(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "What is in this image?".into(),
            images: vec![small_image()],
            rounds: Vec::new(),
        }],
        ..ChatRequest::for_test()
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
}

fn small_image() -> ImageAttachment {
    attachment_from_bytes("shot.png", b"\x89PNG\r\n\x1a\npixels").unwrap()
}

fn temp_workspace(tag: &str) -> lumen_common::testutil::TestDir {
    lumen_common::testutil::TestDir::with_prefix("lumen-direct", tag)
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
}

/// Median of nine runs of one long reply read from a loopback server.
/// `cargo test --release -p lumen-provider perf_stream -- --ignored --nocapture`
#[test]
#[ignore = "timing"]
fn perf_stream_of_many_deltas() {
    const DELTAS: usize = 20_000;
    let cwd = temp_workspace("perf-stream");
    let mut events = vec![
        json!({"type":"message_start","message":{"usage":{"input_tokens":1,"output_tokens":1}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
    ];
    events.extend((0..DELTAS).map(|_| {
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"word "}})
    }));
    events.push(json!({"type":"message_stop"}));
    let anthropic = sse_response(&events);
    let openai = sse_response(&vec![
        json!({"id":"c","object":"chat.completion.chunk","model":"m","choices":[{"index":0,"delta":{"content":"word "},"finish_reason":null}]});
        DELTAS
    ]);
    let openai = (openai.0, openai.1 + "data: [DONE]\n\n");
    let mut request = request_with_cwd(&cwd);
    request.messages[0].images.clear();
    for (name, reply) in [("anthropic", anthropic), ("openai", openai)] {
        let mut runs: Vec<Duration> = (0..9)
            .map(|_| {
                let (base, _rx) = start_server(vec![reply.clone()]);
                let mut pieces = 0usize;
                let mut count = |event: ChatEvent| {
                    pieces += usize::from(matches!(event, ChatEvent::Delta(_)));
                };
                let start = std::time::Instant::now();
                if name == "anthropic" {
                    crate::anthropic::send_anthropic_at(
                        &agent(),
                        &base,
                        "sk-test",
                        &request,
                        &mut count,
                    )
                } else {
                    crate::openai::send_opengateway(
                        &agent(),
                        &base,
                        "sk-test",
                        &request,
                        &mut count,
                    )
                }
                .unwrap();
                let elapsed = start.elapsed();
                assert_eq!(pieces, DELTAS, "{name}");
                elapsed
            })
            .collect();
        runs.sort_unstable();
        eprintln!("{name}: median {:?} min {:?}", runs[4], runs[0]);
    }
}
