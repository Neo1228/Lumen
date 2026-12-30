use super::*;
use crate::sse::SseReader;
use crate::types::{ChatEvent, ChatRequest, Effort, HarnessMode};
use lumen_common::testutil::{TestDir, http};
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn only_models_that_need_responses_use_it_and_custom_bases_never_do() {
    let openai = "https://api.openai.com/v1";
    for model in [
        "gpt-5.4",
        "gpt-5.6-terra",
        "gpt-6-sol",
        "gpt-6.3-astra",
        "gpt-5.3-codex",
        "gpt-5-pro",
        "o3-pro",
    ] {
        assert!(applies("openai", openai, model, true), "{model}");
    }
    // Without tools OpenAI answers on chat completions, except the models it serves only here.
    assert!(!applies("openai", openai, "gpt-6-sol", false));
    assert!(applies("openai", openai, "gpt-5.3-codex", false));
    for model in ["gpt-5.2", "gpt-5-mini", "gpt-4o", "gpt-4.1", "o3", "my-pro"] {
        assert!(!applies("openai", openai, model, true), "{model}");
    }
    let regional = "https://eu.api.openai.com/v1";
    assert!(applies("openai", regional, "gpt-6-sol", true));
    // A custom base may only speak chat completions.
    for base in [
        "http://127.0.0.1:1234/v1",
        "https://api.openai.com.evil.test/v1",
    ] {
        assert!(!applies("openai", base, "gpt-6-sol", true), "{base}");
    }
    let gateway = "https://apis.opengateway.ai/v1";
    let native = |model: &str| applies("lumen-native", gateway, model, true);
    assert!(native("openai/gpt-6.1-terra"));
    assert!(applies("opengateway", gateway, "openai/gpt-6-astra", false));
    assert!(!native("openai/gpt-oss-120b"));
    assert!(!native("anthropic/claude-sonnet-5-6"));
}

fn refusal(status: &str, message: &str) -> String {
    let body = json!({"error": {"message": message}}).to_string();
    http::http_reply(status, "application/json", &[], &body)
}

#[test]
fn a_host_without_responses_is_asked_on_chat_completions_from_then_on() {
    let chat = || {
        let body = json!({"choices": [{"message": {"content": "over chat"}}]}).to_string();
        http::http_reply("200 OK", "application/json", &[], &body)
    };
    let (base, requests) = server(vec![refusal("404 Not Found", "no route"), chat(), chat()]);
    for _ in 0..2 {
        let (result, events) = run(&base);
        result.unwrap();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ChatEvent::Done { text } if text == "over chat"))
        );
    }
    let paths: Vec<String> = requests.try_iter().map(|(path, _)| path).collect();
    assert_eq!(
        paths,
        ["/responses", "/chat/completions", "/chat/completions"]
    );
}

#[test]
fn a_chat_refusal_after_the_fallback_names_both_endpoints() {
    let (base, _requests) = server(vec![
        refusal("405 Method Not Allowed", "no"),
        refusal("400 Bad Request", "tools are not supported for this model"),
    ]);
    let error = run(&base).0.unwrap_err().to_string();
    for part in [
        format!("{base}/responses"),
        format!("{base}/chat/completions"),
        "tools are not supported".to_owned(),
    ] {
        assert!(error.contains(&part), "{error}");
    }
}

#[test]
fn a_chat_transcript_is_sent_as_stateless_input_items() {
    let messages = vec![
        json!({"role": "system", "content": "be brief"}),
        json!({"role": "user", "content": [
            {"type": "text", "text": "look"},
            {"type": "image_url", "image_url": {"url": "data:image/png;base64,AA=="}},
        ]}),
        json!({
            "role": "assistant",
            "content": null,
            "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"cut\"}"}},
                {"id": "c2", "type": "function", "function": {"name": "list_dir", "arguments": "{}"}},
            ],
            "responses_items": [
                {"type": "reasoning", "id": "rs_1", "encrypted_content": "sealed", "lumen_source": "here"},
                {"type": "function_call", "id": "fc_1", "call_id": "c1", "name": "read_file", "lumen_source": "here"},
                {"type": "reasoning", "id": "rs_other", "encrypted_content": "x", "lumen_source": "elsewhere"},
            ],
        }),
        json!({"role": "tool", "tool_call_id": "c1", "content": "text"}),
    ];
    let tools = json!([{"type": "function", "function": {"name": "list_dir", "description": "d", "parameters": {"type": "object"}}}]);
    let body = Turn {
        model: "gpt-6-sol",
        messages: &messages,
        tools: Some(&tools),
        prompt_cache_key: Some("k"),
        reasoning_effort: Some("high"),
        web_search: false,
    }
    .body("here", true);
    assert_eq!(body["store"], false);
    assert_eq!(body["reasoning"], json!({"effort": "high"}));
    assert_eq!(
        body["tools"],
        json!([{"type": "function", "name": "list_dir", "description": "d", "parameters": {"type": "object"}, "strict": false}])
    );
    let input = body["input"].as_array().unwrap();
    assert_eq!(input[0], json!({"role": "system", "content": "be brief"}));
    assert_eq!(
        input[1]["content"][1],
        json!({"type": "input_image", "image_url": "data:image/png;base64,AA=="})
    );
    // The item made by another endpoint stays behind, and the arguments are the transcript's.
    assert_eq!(
        input[2..],
        [
            json!({"type": "reasoning", "id": "rs_1", "encrypted_content": "sealed"}),
            json!({"type": "function_call", "id": "fc_1", "call_id": "c1", "name": "read_file", "arguments": "{\"path\":\"cut\"}"}),
            json!({"type": "function_call", "call_id": "c2", "name": "list_dir", "arguments": "{}"}),
            json!({"type": "function_call_output", "call_id": "c1", "output": "text"}),
        ]
    );
    let mut chat = messages;
    strip_items(&mut chat);
    assert!(chat.iter().all(|message| message.get(ITEMS_KEY).is_none()));
}

fn sse(events: &[Value]) -> String {
    let body: String = events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    http::http_reply("200 OK", "text/event-stream", &[], &body)
}

/// A loopback server answering one reply per request, with the requests it was sent.
fn server(replies: Vec<String>) -> (String, mpsc::Receiver<(String, Value)>) {
    let (tx, rx) = mpsc::channel();
    let base = http::serve_replies(replies, move |request| {
        let (head, body) = http::split_http_request(&request);
        let path = head.split_whitespace().nth(1).unwrap_or_default();
        let body = serde_json::from_slice(body).unwrap_or_default();
        let _ = tx.send((path.to_owned(), body));
    });
    (base, rx)
}

fn run(base: &str) -> (Result<(), ProviderError>, Vec<ChatEvent>) {
    let dir = TestDir::with_prefix("lumen-responses", "loop").canonical();
    let request = ChatRequest {
        provider: "lumen-native".into(),
        model: "openai/gpt-6-sol".into(),
        effort: Effort::Medium,
        mode: HarnessMode::Full,
        cwd: dir.to_path_buf(),
        ..ChatRequest::for_test()
    };
    let agent =
        crate::http::new_agent(|config| config.timeout_global(Some(Duration::from_secs(30))));
    let mut events = Vec::new();
    let result = crate::native::send_native(&agent, base, "k", &request, &mut |event| {
        events.push(event);
    });
    (result, events)
}

#[test]
fn a_tool_turn_replays_the_models_reasoning_with_the_result() {
    let call = sse(&[
        json!({"type": "response.output_item.done", "item": {"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "sealed"}}),
        json!({"type": "response.output_item.done", "item": {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "list_dir", "arguments": "{\"path\":\".\"}"}}),
        json!({"type": "response.completed", "response": {"usage": {
            "input_tokens": 100, "output_tokens": 20,
            "input_tokens_details": {"cached_tokens": 40, "cache_write_tokens": 10},
        }}}),
    ]);
    let answer = sse(&[
        json!({"type": "response.output_item.added", "item": {"type": "message"}}),
        json!({"type": "response.output_text.delta", "delta": "Do"}),
        json!({"type": "response.output_text.delta", "delta": "ne."}),
        json!({"type": "response.output_item.done", "item": {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Done."}]}}),
        json!({"type": "response.completed", "response": {"usage": {"input_tokens": 150, "output_tokens": 5}}}),
    ]);
    let (base, requests) = server(vec![call, answer]);
    let (result, events) = run(&base);
    result.unwrap();

    let (path, first) = requests.recv().unwrap();
    assert_eq!(path, "/responses");
    assert_eq!(first["model"], "openai/gpt-6-sol");
    assert_eq!(first["store"], false);
    assert!(
        first["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|tool| tool["name"].is_string() && tool.get("function").is_none())
    );

    let (_, second) = requests.recv().unwrap();
    let input = second["input"].as_array().unwrap();
    let at = input
        .iter()
        .position(|item| item["type"] == "reasoning")
        .unwrap();
    assert_eq!(input[at]["encrypted_content"], "sealed");
    assert!(input[at].get(SOURCE_KEY).is_none());
    assert_eq!(input[at + 1]["call_id"], "call_1");
    assert_eq!(input[at + 1]["arguments"], "{\"path\":\".\"}");
    assert_eq!(input[at + 2]["type"], "function_call_output");
    assert_eq!(input[at + 2]["call_id"], "call_1");

    assert!(
        events
            .iter()
            .any(|event| matches!(event, ChatEvent::CacheWrite { tokens: 10 }))
    );
    assert!(events.iter().any(|event| matches!(
        event,
        ChatEvent::Usage {
            input_tokens: 250,
            output_tokens: 25,
            cached_input_tokens: 40,
            ..
        }
    )));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ChatEvent::Done { text } if text == "Done."))
    );
}

#[test]
fn a_cut_off_answer_says_why_and_runs_no_cut_off_call() {
    let cut = sse(&[
        json!({"type": "response.output_item.done", "item": {"type": "reasoning", "id": "rs_1", "encrypted_content": "sealed"}}),
        json!({"type": "response.output_item.done", "item": {"type": "function_call", "status": "incomplete", "call_id": "c1", "name": "write_file", "arguments": "{\"path\":\"a\",\"content\":\"ha"}}),
        json!({"type": "response.incomplete", "response": {"status": "incomplete", "incomplete_details": {"reason": "max_output_tokens"}}}),
    ]);
    // One round asks the model to go on; a second cut ends the turn.
    let (base, requests) = server(vec![cut.clone(), cut]);
    let (result, events) = run(&base);
    result.unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        ChatEvent::Status(status) if status == "response stopped at the output token limit"
    )));
    // The only row is the notice: no call ran.
    assert!(events.iter().all(|event| !matches!(
        event,
        ChatEvent::Tool(row) if row.name != crate::wire::STOP_NOTICE_ROW
    )));
    assert_eq!(requests.try_iter().count(), 2);
}

#[test]
fn a_failed_response_and_a_cut_stream_are_errors() {
    let failed = sse(&[json!({"type": "response.failed", "response": {"error": {
        "code": "context_length_exceeded", "message": "too long",
    }}})]);
    let cut = sse(&[json!({"type": "response.output_text.delta", "delta": "half"})]);
    for (reply, expected) in [
        (failed, "context_length_exceeded"),
        (cut, "before response.completed"),
    ] {
        // A cut answer is retried; every attempt is cut again.
        let (base, _requests) = server(vec![reply; 4]);
        let (result, _) = run(&base);
        let error = result.unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn reasoning_another_key_cannot_read_is_left_out_and_sent_again() {
    let refused = http::http_reply(
        "400 Bad Request",
        "application/json",
        &[],
        r#"{"error":{"message":"The encrypted content could not be verified."}}"#,
    );
    let answer = sse(&[
        json!({"type": "response.completed", "response": {"output": [
            {"type": "message", "content": [{"type": "output_text", "text": "ok"}]},
        ]}}),
    ]);
    let (base, requests) = server(vec![refused, answer]);
    let source = format!("{base} gpt-6-sol");
    let messages = vec![
        json!({"role": "user", "content": "go"}),
        json!({"role": "assistant", "content": "earlier", "responses_items": [
            {"type": "reasoning", "id": "rs_1", "encrypted_content": "stale", "lumen_source": source},
        ]}),
    ];
    let cancel = AtomicBool::new(false);
    let agent =
        crate::http::new_agent(|config| config.timeout_global(Some(Duration::from_secs(30))));
    let (response, streamed) = post(
        Target {
            agent: &agent,
            base: &base,
            key: "k",
            cancel: &cancel,
        },
        &Turn {
            model: "gpt-6-sol",
            messages: &messages,
            tools: None,
            prompt_cache_key: None,
            reasoning_effort: None,
            web_search: false,
        },
        &mut None,
        &mut |_| {},
    )
    .unwrap();
    assert!(streamed);
    assert_eq!(response["choices"][0]["message"]["content"], "ok");
    let has_reasoning = || {
        let (_, body) = requests.recv().unwrap();
        body["input"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["type"] == "reasoning")
    };
    assert!(has_reasoning());
    assert!(!has_reasoning());
}

#[test]
fn a_line_over_the_readers_limit_is_still_refused() {
    let line = format!("data: {}\n\n", "a".repeat(64));
    let mut small = SseReader::with_line_limit(line.as_bytes(), 32);
    assert!(small.next_payload().is_err());
    let huge = format!("data: {}\n\n", "a".repeat(crate::sse::MAX_SSE_LINE_BYTES));
    assert!(SseReader::new(huge.as_bytes()).next_payload().is_err());
    assert!(
        SseReader::with_line_limit(huge.as_bytes(), MAX_ITEM_BYTES)
            .next_payload()
            .is_ok()
    );
}
