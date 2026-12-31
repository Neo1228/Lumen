use super::retry::*;
use super::*;
use std::time::Duration;

#[test]
fn buffered_error_prefers_latest_non_auth_failure() {
    let mut sink: Vec<ChatEvent> = Vec::new();
    let mut emit = |event| sink.push(event);
    let mut state = EmitState {
        emit: &mut emit,
        output_emitted: false,
        buffered_error: None,
        pricing: crate::model_table::ModelPricing::default(),
    };
    state.handle(ChatEvent::Error(
        "API error: HTTP 401: invalid api key".into(),
    ));
    state.handle(ChatEvent::Error(
        "API error: HTTP 500: upstream boom".into(),
    ));
    state.handle(ChatEvent::Error(
        "API error: HTTP 401: invalid api key".into(),
    ));
    assert_eq!(
        state.buffered_error.as_ref().map(|f| f.message.as_str()),
        Some("API error: HTTP 500: upstream boom")
    );
    state.handle(ChatEvent::Error("API error: HTTP 502: bad gateway".into()));
    assert_eq!(
        state.buffered_error.as_ref().map(|f| f.message.as_str()),
        Some("API error: HTTP 502: bad gateway")
    );
}

fn spec(provider: &str, id: &str, available: bool) -> ModelSpec {
    ModelSpec {
        provider: provider.to_string(),
        provider_label: provider.to_string(),
        id: id.to_string(),
        label: id.to_string(),
        efforts: Effort::for_provider(provider),
        available,
        note: String::new(),
        agentic: false,
    }
}

#[test]
fn classifies_http_and_transport_failures() {
    assert_eq!(
        classify_error(&ProviderError::Status {
            status: 401,
            message: "bad key".to_string(),
            retry_after: None,
        }),
        FailureKind::Auth
    );
    assert_eq!(
        classify_error(&ProviderError::Status {
            status: 403,
            message: "forbidden".to_string(),
            retry_after: None,
        }),
        FailureKind::Auth
    );
    assert_eq!(
        classify_error(&ProviderError::Status {
            status: 429,
            message: "slow down".to_string(),
            retry_after: None,
        }),
        FailureKind::Transient
    );
    assert_eq!(
        classify_error(&ProviderError::Status {
            status: 408,
            message: "timeout".to_string(),
            retry_after: None,
        }),
        FailureKind::Transient
    );
    assert_eq!(
        classify_error(&ProviderError::Status {
            status: 425,
            message: "too early".to_string(),
            retry_after: None,
        }),
        FailureKind::Transient
    );
    assert_eq!(
        classify_error(&ProviderError::Status {
            status: 503,
            message: "unavailable".to_string(),
            retry_after: None,
        }),
        FailureKind::Transient
    );
    assert_eq!(
        classify_error(&ProviderError::Status {
            status: 400,
            message: "bad request".to_string(),
            retry_after: None,
        }),
        FailureKind::Permanent
    );
    assert_eq!(
        classify_error(&ProviderError::Status {
            status: 404,
            message: "missing".to_string(),
            retry_after: None,
        }),
        FailureKind::Permanent
    );
    assert_eq!(
        classify_error(&io_error("broken pipe")),
        FailureKind::Transient
    );
    assert_eq!(
        classify_error(&ProviderError::Request(Box::new(ureq::Error::Timeout(
            ureq::Timeout::Global
        )))),
        FailureKind::Transient
    );
    assert_eq!(
        classify_error(&ProviderError::ReadBody(Box::new(
            ureq::Error::ConnectionFailed
        ))),
        FailureKind::Transient
    );
    assert_eq!(
        classify_error(&ProviderError::Request(Box::new(ureq::Error::BadUri(
            "no scheme".to_string()
        )))),
        FailureKind::Permanent
    );
    // A refused certificate is the same on every attempt.
    let refused = lumen_common::net_tls::Refused::new("api.test", &"UnknownIssuer");
    assert_eq!(
        classify_error(&ProviderError::Request(Box::new(ureq::Error::Io(
            std::io::Error::other(refused)
        )))),
        FailureKind::Permanent
    );
    // An error object inside a 200 stream is classified by the status it carries, not by
    // what its message says.
    for (status, kind) in [
        (Some(502), FailureKind::Transient),
        (Some(429), FailureKind::Transient),
        (Some(401), FailureKind::Auth),
        (Some(400), FailureKind::Permanent),
        (None, FailureKind::Permanent),
    ] {
        let err = ProviderError::Stream {
            message: "connection timed out".to_string(),
            status,
        };
        assert_eq!(classify_error(&err), kind, "{status:?}");
    }
    assert_eq!(
        classify_error(&ProviderError::Api(
            "request failed: connection refused".to_string()
        )),
        FailureKind::Permanent
    );
    assert_eq!(
        classify_error(&ProviderError::Parse("bad json".to_string())),
        FailureKind::Permanent
    );
    assert_eq!(
        classify_error(&ProviderError::Cancelled),
        FailureKind::Cancelled
    );
}

#[test]
fn retry_plan_rotates_bases_and_disables_auth_failed_keys() {
    let mut plan = RetryPlan::new(2, 2, 2);
    assert_eq!(plan.next_target(), Some((0, 0)));
    assert!(plan.advance(0, 0, FailureKind::Transient));
    assert_eq!(plan.next_target(), Some((0, 1)));
    assert!(plan.advance(0, 1, FailureKind::Transient));
    assert_eq!(plan.next_target(), Some((1, 0)));
    assert!(plan.advance(1, 0, FailureKind::Auth));
    assert_eq!(plan.next_target(), Some((0, 0)));
    let mut single = RetryPlan::new(1, 1, 3);
    assert_eq!(single.next_target(), Some((0, 0)));
    assert!(!single.advance(0, 0, FailureKind::Auth));
    assert_eq!(single.next_target(), None);
}

#[test]
fn retry_delay_backs_off_exponentially_and_caps() {
    assert_eq!(retry_delay_ms(0, 150), 150);
    assert_eq!(retry_delay_ms(1, 150), 300);
    assert_eq!(retry_delay_ms(2, 150), 600);
    assert_eq!(retry_delay_ms(10, 150), 2_000);
    assert_eq!(retry_delay_ms(0, 0), 0);
    assert_eq!(parse_retry_base_ms(Some("25")), 25);
    assert_eq!(parse_retry_base_ms(Some("bad")), 150);
    assert_eq!(parse_retry_base_ms(None), 150);
}

// --- key rotation against a loopback gateway ----------------------------------------------------

mod rotation {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::{ChatMessage, Role};

    /// Answers by bearer token: `bad` is rejected (401), `flaky` fails (503), anything else streams `ok`.
    /// Returns the base URL and the tokens in the order they arrived.
    fn gateway() -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let base = format!(
            "http://127.0.0.1:{}",
            listener.local_addr().expect("local addr").port()
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let log = Arc::clone(&log);
                std::thread::spawn(move || answer(stream, &log));
            }
        });
        (base, seen)
    }

    fn answer(mut stream: TcpStream, log: &Mutex<Vec<String>>) {
        let mut seen = Vec::new();
        let mut chunk = [0u8; 4096];
        let head_end = loop {
            if let Some(at) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
                break at + 4;
            }
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(n) => seen.extend_from_slice(&chunk[..n]),
            }
        };
        let head = String::from_utf8_lossy(&seen[..head_end]).to_string();
        let length = head
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-length:")?
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0);
        while seen.len() < head_end + length {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => seen.extend_from_slice(&chunk[..n]),
            }
        }
        let token = head
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("authorization: bearer ")
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        if let Ok(mut log) = log.lock() {
            log.push(token.clone());
        }
        let reply = match token.as_str() {
            "bad" => error_reply(401, "Unauthorized", "invalid api key"),
            "flaky" => error_reply(503, "Service Unavailable", "upstream boom"),
            _ => {
                let sse =
                    "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                    sse.len()
                )
            }
        };
        let _ = stream.write_all(reply.as_bytes());
    }

    fn error_reply(status: u16, reason: &str, message: &str) -> String {
        let body = format!("{{\"error\":{{\"message\":\"{message}\"}}}}");
        format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn registry(keys: &[&str], base: &str) -> ProviderRegistry {
        ProviderRegistry {
            models: vec![spec("opengateway", "m", true)],
            opengateway_keys: keys.iter().map(|key| (*key).into()).collect(),
            opengateway_bases: vec![base.to_string()],
            anthropic_keys: Vec::new(),
            anthropic_base: "https://api.anthropic.com".to_string(),
            gemini_keys: Vec::new(),
            gemini_base: "https://generativelanguage.googleapis.com".to_string(),
            codex_path: None,
            acp_agents: Vec::new(),
            claude_path: None,
            openai: openai_compat::Endpoint {
                base: base.to_string(),
                keys: Vec::new(),
                custom_base: false,
            },
            ollama_base: "http://127.0.0.1:11434".to_string(),
            data_dir: std::env::temp_dir(),
            agent: new_agent(|config| config.timeout_global(Some(Duration::from_secs(60)))),
            stream_agent: streaming_agent(),
            preferred_key: AtomicUsize::new(0),
            rejected_keys: keys.iter().map(|_| AtomicBool::new(false)).collect(),
            retry_base_ms: 0,
            breaker: breaker::Breaker::default(),
            fakes: crate::fake::Fakes::default(),
        }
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

    fn send(registry: &ProviderRegistry) -> (Result<(), ProviderError>, Vec<ChatEvent>) {
        let mut events = Vec::new();
        let result = registry.send(&request(), &mut |event| events.push(event));
        (result, events)
    }

    fn tokens(seen: &Mutex<Vec<String>>) -> Vec<String> {
        seen.lock().map(|log| log.clone()).unwrap_or_default()
    }

    #[test]
    fn the_default_model_can_work_on_the_project() {
        let mut registry = registry(&["good"], "http://127.0.0.1:9");
        registry.models = vec![
            spec("opengateway", "m", true),
            spec("lumen-native", "m", true),
        ];
        registry.models[0].agentic = false;
        registry.models[1].agentic = true;
        assert_eq!(
            registry.default_model().map(|spec| spec.provider.as_str()),
            Some("lumen-native")
        );
    }

    #[test]
    fn a_failed_request_is_never_answered_by_another_model() {
        let (base, seen) = gateway();
        let mut registry = registry(&["bad"], &base);
        let mut other = spec("opengateway", "other", true);
        other.agentic = false;
        registry.models.push(other);
        let (result, events) = send(&registry);
        assert!(result.is_err());
        assert_eq!(
            tokens(&seen).len(),
            1,
            "a rejected key is not retried elsewhere"
        );
        assert!(!events.iter().any(
            |event| matches!(event, ChatEvent::Status(text) if text.contains("falling back"))
        ));
    }

    #[test]
    fn a_rejected_key_is_tried_last_by_later_requests_of_the_session() {
        let (base, seen) = gateway();
        let registry = registry(&["bad", "flaky"], &base);
        let (first, _) = send(&registry);
        assert!(first.is_err());
        let first_round = tokens(&seen);
        assert_eq!(first_round.first().map(String::as_str), Some("bad"));
        let (second, _) = send(&registry);
        assert!(second.is_err());
        let all = tokens(&seen);
        assert_eq!(
            all.get(first_round.len()).map(String::as_str),
            Some("flaky"),
            "the key the gateway rejected must not lead the next request: {all:?}"
        );
    }

    #[test]
    fn a_gateway_that_keeps_failing_is_paused_instead_of_hammered() {
        let (base, seen) = gateway();
        let registry = registry(&["flaky"], &base);
        // Each request makes up to 3 attempts; the breaker opens at 4 consecutive transient failures.
        let (first, _) = send(&registry);
        assert!(
            matches!(first, Err(ProviderError::Status { status: 503, .. })),
            "{first:?}"
        );
        assert_eq!(tokens(&seen).len(), 3);
        let (second, _) = send(&registry);
        assert!(second.is_err());
        assert_eq!(
            tokens(&seen).len(),
            4,
            "the fourth failure opened the breaker"
        );
        // Open: the next request never reaches the server and says why.
        let (third, events) = send(&registry);
        assert_eq!(
            tokens(&seen).len(),
            4,
            "no request while the breaker is open"
        );
        let text = events.iter().rev().find_map(|event| match event {
            ChatEvent::Error(message) => Some(message.message.clone()),
            _ => None,
        });
        assert!(
            text.as_deref()
                .is_some_and(|m| m.contains("failing repeatedly") && m.contains("paused")),
            "{third:?} {text:?}"
        );
    }

    #[test]
    fn error_reports_the_cause_not_the_last_credential_tried() {
        let (base, _) = gateway();
        let registry = registry(&["flaky", "bad"], &base);
        // Request 1 teaches the session that `bad` is rejected; in request 2 it is the last key tried.
        let _ = send(&registry);
        let (result, events) = send(&registry);
        assert!(
            matches!(result, Err(ProviderError::Status { status: 503, .. })),
            "{result:?}"
        );
        let message = events.iter().rev().find_map(|event| match event {
            ChatEvent::Error(message) => Some(message.message.as_str()),
            _ => None,
        });
        assert_eq!(message, Some("API error: HTTP 503: upstream boom"));
    }

    #[test]
    fn a_demoted_key_is_still_reachable_once_the_others_are_exhausted() {
        let mut plan = RetryPlan::new(2, 1, 3);
        plan.demote_key(0);
        assert_eq!(plan.next_target(), Some((1, 0)));
        // Once the preferred key is exhausted the demoted one is still reachable.
        for _ in 0..3 {
            plan.advance(1, 0, FailureKind::Transient);
        }
        assert_eq!(plan.next_target(), Some((0, 0)));
    }

    #[test]
    fn an_openai_compatible_server_answers_and_a_rejected_key_moves_to_the_next() {
        let (base, seen) = gateway();
        let mut registry = registry(&["unused"], &base);
        registry.openai = openai_compat::Endpoint {
            base,
            keys: vec!["bad".into(), "good".into()],
            custom_base: true,
        };
        registry.models = vec![spec("openai", "local-model", true)];
        let mut request = request();
        request.provider = "openai".into();
        request.model = "local-model".into();
        let mut events = Vec::new();
        registry
            .send(&request, &mut |event| events.push(event))
            .unwrap();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ChatEvent::Done { text } if text == "ok"))
        );
        assert_eq!(*seen.lock().unwrap(), ["bad", "good"]);
    }

    #[test]
    fn a_typed_model_id_is_offered_kept_and_sendable() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-custom-model", "registry");
        let mut base = registry(&["key"], "http://127.0.0.1:9");
        base.data_dir = dir.to_path_buf();
        let targets = base.custom_model_targets("vendor/next-model");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].provider, "opengateway");
        assert!(base.custom_model_targets("two words").is_empty());
        assert!(
            base.with_custom_model("claude-cli", "vendor/next-model")
                .is_none()
        );
        let next = base
            .with_custom_model("opengateway", "vendor/next-model")
            .unwrap();
        assert!(next.find("opengateway", "vendor/next-model").is_some());
        // A later discovery reads it back from the catalog file.
        let catalog = discovery::load(&dir);
        assert_eq!(catalog.custom["opengateway"], ["vendor/next-model"]);
    }
}

fn io_error(text: &'static str) -> ProviderError {
    ProviderError::Io {
        context: "test",
        source: std::io::Error::other(text),
    }
}

// --- survivors of `cargo mutants` on retry.rs ---
