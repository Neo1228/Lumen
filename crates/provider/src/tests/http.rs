//! Loopback end-to-end tests of the streaming transport (no network).

use std::io::Write;
use std::net::TcpListener;
use std::time::Duration;

use crate::http::{MAX_ERROR_BODY_BYTES, capped_error_text, new_agent};
use crate::openai::send_opengateway;
use crate::{ChatEvent, ChatMessage, ChatRequest, ProviderError, Role};

/// Serve one connection: read the request head, write each piece with a pause between them.
fn serve_once(pieces: Vec<Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let _ = lumen_common::testutil::read_http_request(&mut stream);
        for piece in pieces {
            let _ = stream.write_all(&piece);
            let _ = stream.flush();
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    base
}

fn request() -> ChatRequest {
    ChatRequest {
        provider: "opengateway".into(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "hi".into(),
            images: Vec::new(),
            rounds: Vec::new(),
        }],
        ..ChatRequest::for_test()
    }
}

fn run(base: &str) -> (Result<(), ProviderError>, Vec<ChatEvent>) {
    let agent = new_agent(|config| config.timeout_global(Some(Duration::from_secs(10))));
    let mut events = Vec::new();
    let result = send_opengateway(&agent, base, "key", &request(), &mut |event| {
        // Sent before the request; its causes are tested with the prefix watch.
        if !matches!(event, ChatEvent::CacheBreak { .. }) {
            events.push(event);
        }
    });
    (result, events)
}

#[test]
fn rate_limit_response_carries_status_message_and_retry_after() {
    let body = r#"{"error":{"message":"slow down"}}"#;
    let reply = format!(
        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 2\r\nX-RateLimit-Remaining: 0\r\nX-RateLimit-Limit: 60\r\nX-RateLimit-Reset: 3600s\r\nX-Request-Id: req-123\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let base = serve_once(vec![reply.into_bytes()]);
    let (result, events) = run(&base);
    let err = result.unwrap_err();
    assert!(
        matches!(&err, ProviderError::Status { status: 429, message, retry_after }
            if message == "slow down" && *retry_after == Some(Duration::from_secs(2))),
        "{err:?}"
    );
    assert_eq!(events.len(), 2, "{events:?}");
    match &events[0] {
        ChatEvent::ResponseHeaders(headers) => {
            assert_eq!(headers.rate_limit_remaining, Some(0));
            assert_eq!(headers.rate_limit_limit, Some(60));
            assert!(headers.rate_limit_reset.is_some());
            assert_eq!(headers.retry_after_secs, Some(2));
            assert_eq!(headers.request_id.as_deref(), Some("req-123"));
        }
        other => panic!("expected response headers, got {other:?}"),
    }
    assert_eq!(
        events[1],
        ChatEvent::Error("API error: HTTP 429: slow down".into())
    );
}

#[test]
fn stream_with_crlf_and_utf8_split_across_tcp_writes() {
    let event =
        "data: {\"choices\":[{\"delta\":{\"content\":\"h\u{e9}llo \u{4e16}\u{754c}\"}}]}\r\n\r\n";
    let bytes = event.as_bytes();
    // Cut inside the two-byte "é" and again inside a three-byte CJK character.
    let cut_a = event.find('\u{e9}').unwrap() + 1;
    let cut_b = event.find('\u{4e16}').unwrap() + 1;
    let head =
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n".to_vec();
    let base = serve_once(vec![
        head,
        bytes[..cut_a].to_vec(),
        bytes[cut_a..cut_b].to_vec(),
        bytes[cut_b..].to_vec(),
        b"data: [DONE]\r\n\r\n".to_vec(),
    ]);
    let (result, events) = run(&base);
    result.unwrap();
    assert_eq!(
        events,
        vec![
            ChatEvent::Delta("h\u{e9}llo \u{4e16}\u{754c}".into()),
            ChatEvent::Done {
                text: "h\u{e9}llo \u{4e16}\u{754c}".into()
            }
        ]
    );
}

#[test]
fn error_body_reads_stop_at_the_cap() {
    // An endless body: an uncapped read would never return.
    let text = capped_error_text(std::io::repeat(b'x'));
    assert_eq!(text.len() as u64, MAX_ERROR_BODY_BYTES);
    assert_eq!(capped_error_text(&b"short"[..]), "short");
}

#[test]
fn a_cut_gateway_answer_goes_on_and_a_length_stop_is_said() {
    let sse = |text: &str, finish: &str| {
        let body = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}},\"finish_reason\":{finish}}}]}}\n\n"
        );
        lumen_common::testutil::http::http_reply("200 OK", "text/event-stream", &[], &body)
    };
    let base = lumen_common::testutil::http::serve_replies(
        vec![
            sse("a", "null"),
            sse("b", "\"length\""),
            sse("c", "\"length\""),
        ],
        |_| {},
    );
    let (result, events) = run(&base);
    result.unwrap();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ChatEvent::Done { text } if text == "abc"))
    );
    assert!(events.iter().any(|event| matches!(
        event,
        ChatEvent::Status(status) if status == "response stopped at the output token limit"
    )));
}
