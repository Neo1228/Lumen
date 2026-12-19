//! Loopback end-to-end tests of the streaming transport (no network).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::http::{MAX_ERROR_BODY_BYTES, new_agent, parse_retry_after, read_capped};
use crate::openai::send_opengateway;
use crate::{ChatEvent, ChatMessage, ChatRequest, Effort, HarnessMode, ProviderError, Role};

/// Serve one connection: read the request head, write each piece with a pause between them.
fn serve_once(pieces: Vec<Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut seen = Vec::new();
        let mut chunk = [0u8; 4096];
        while !String::from_utf8_lossy(&seen).contains("\r\n\r\n") {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(n) => seen.extend_from_slice(&chunk[..n]),
            }
        }
        // The body may still be in flight; give it a moment, then answer.
        std::thread::sleep(Duration::from_millis(50));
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
        model: "m".into(),
        effort: Effort::High,
        mode: HarnessMode::Plan,
        cwd: std::env::temp_dir(),
        system: String::new(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "hi".into(),
            images: Vec::new(),
        }],
        cancel: Arc::new(AtomicBool::new(false)),
        approval: None,
        mcp_servers: Vec::new(),
        agent_session: None,
    }
}

fn run(base: &str) -> (Result<(), ProviderError>, Vec<ChatEvent>) {
    let agent = new_agent(|config| config.timeout_global(Some(Duration::from_secs(10))));
    let mut events = Vec::new();
    let result = send_opengateway(&agent, base, "key", &request(), &mut |event| {
        events.push(event);
    });
    (result, events)
}

#[test]
fn retry_after_seconds_are_parsed_and_clamped() {
    for (raw, expected) in [
        ("3", Some(3)),
        (" 7 ", Some(7)),
        ("0", Some(0)),
        ("3600", Some(30)),
        ("Wed, 21 Oct 2026 07:28:00 GMT", None),
        ("-1", None),
        ("", None),
    ] {
        assert_eq!(
            parse_retry_after(raw),
            expected.map(Duration::from_secs),
            "{raw:?}"
        );
    }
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
fn stream_closed_without_done_still_finishes_with_a_status_note() {
    let head = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
    let base = serve_once(vec![
        head,
        b"data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n".to_vec(),
    ]);
    let (result, events) = run(&base);
    result.unwrap();
    assert!(events.contains(&ChatEvent::Status("stream ended without [DONE]".into())));
    assert_eq!(
        events.last(),
        Some(&ChatEvent::Done {
            text: "partial".into()
        })
    );
}

#[test]
fn error_body_reads_stop_at_the_cap() {
    // An endless body: an uncapped read would never return.
    let text = read_capped(std::io::repeat(b'x'));
    assert_eq!(text.len() as u64, MAX_ERROR_BODY_BYTES);
    assert_eq!(read_capped(&b"short"[..]), "short");
}

#[test]
fn oversized_error_body_still_reports_status_and_a_bounded_message() {
    let body = format!("{{\"pad\":\"{}\"}}", "x".repeat(200_000));
    let reply = format!(
        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let base = serve_once(vec![reply.into_bytes()]);
    let (result, _) = run(&base);
    let err = result.unwrap_err();
    assert!(
        matches!(&err, ProviderError::Status { status: 500, message, .. } if message.chars().count() <= 600),
        "{err:?}"
    );
}

#[test]
fn openai_request_body_carries_the_selected_effort() {
    use std::sync::mpsc;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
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
        if let Some(start) = body_start {
            let _ = tx.send(seen[start..].to_vec());
        }
        let reply = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";
        let _ = stream.write_all(reply.as_bytes());
    });
    let base = format!("http://127.0.0.1:{port}");
    let (result, _) = run(&base);
    result.unwrap();
    let body: serde_json::Value =
        serde_json::from_slice(&rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default())
            .unwrap_or_default();
    assert_eq!(body["reasoning_effort"], serde_json::json!("high"));
}
