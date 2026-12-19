use super::retry::*;
use super::*;
use std::time::Duration;

#[test]
fn plan_can_start_at_the_last_good_key() {
    let mut plan = RetryPlan::new(3, 1, 2);
    assert_eq!(plan.next_target(), Some((0, 0)));
    plan.start_at_key(2);
    assert_eq!(plan.next_target(), Some((2, 0)));
    plan.start_at_key(9);
    assert_eq!(plan.next_target(), Some((2, 0)));
}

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
        state.buffered_error.as_deref(),
        Some("API error: HTTP 500: upstream boom")
    );
    state.handle(ChatEvent::Error("API error: HTTP 502: bad gateway".into()));
    assert_eq!(
        state.buffered_error.as_deref(),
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
fn retry_plan_single_pair_attempts_three_times() {
    let mut plan = RetryPlan::new(1, 1, 3);
    assert_eq!(plan.next_target(), Some((0, 0)));
    assert!(plan.advance(0, 0, FailureKind::Transient));
    assert_eq!(plan.attempt_count(0, 0), 1);
    assert_eq!(plan.next_target(), Some((0, 0)));
    assert!(plan.advance(0, 0, FailureKind::Transient));
    assert_eq!(plan.attempt_count(0, 0), 2);
    assert_eq!(plan.next_target(), Some((0, 0)));
    assert!(!plan.advance(0, 0, FailureKind::Transient));
    assert_eq!(plan.next_target(), None);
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
fn permanent_and_cancelled_stop_plan() {
    let mut plan = RetryPlan::new(2, 1, 3);
    assert!(!plan.advance(0, 0, FailureKind::Permanent));
    assert!(!plan.advance(0, 0, FailureKind::Cancelled));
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

#[test]
fn fallback_prefers_same_provider_then_any_available() {
    let models = vec![
        spec("opengateway", "primary", true),
        spec("opengateway", "down", false),
        spec("opengateway", "secondary", true),
        spec("claude-cli", "claude", true),
        spec("ollama", "local", true),
    ];
    let same = select_fallback(&models, "opengateway", "primary");
    assert_eq!(same.map(|m| m.id.as_str()), Some("secondary"));

    let other = select_fallback(&models, "codex-cli", "codex");
    assert_eq!(other.map(|m| m.provider.as_str()), Some("opengateway"));
    let other_id = other.map(|m| m.id.as_str());
    assert_eq!(other_id, Some("primary"));

    let no_other = vec![spec("opengateway", "only", true)];
    assert!(select_fallback(&no_other, "opengateway", "only").is_none());
}

#[test]
fn emit_state_suppresses_errors_and_tracks_output() {
    let mut events: Vec<ChatEvent> = Vec::new();
    let output_emitted;
    {
        let mut emit = |event: ChatEvent| events.push(event);
        let mut state = EmitState {
            emit: &mut emit,
            output_emitted: false,
            buffered_error: None,
            pricing: crate::model_table::ModelPricing::default(),
        };
        state.handle(ChatEvent::Status("retrying".to_string()));
        state.handle(ChatEvent::Error("transient".to_string()));
        assert!(!state.output_emitted);
        state.handle(ChatEvent::Delta("hi".to_string()));
        output_emitted = state.output_emitted;
        state.handle(ChatEvent::Error("late".to_string()));
        assert_eq!(state.buffered_error.as_deref(), Some("late"));
    }
    assert!(output_emitted);
    assert_eq!(
        events,
        vec![
            ChatEvent::Status("retrying".to_string()),
            ChatEvent::Delta("hi".to_string()),
        ]
    );
}

#[test]
fn retry_after_raises_the_wait_but_never_lowers_it() {
    let hint = Some(Duration::from_secs(7));
    // `unit = 1.0` is the top of the jitter range: the plain exponential delay.
    assert_eq!(
        delay_before_retry(0, 150, hint, 1.0),
        Duration::from_secs(7)
    );
    assert_eq!(
        delay_before_retry(0, 150, hint, 0.0),
        Duration::from_secs(7),
        "jitter never shortens the server's hint"
    );
    assert_eq!(
        delay_before_retry(0, 150, None, 1.0),
        Duration::from_millis(150)
    );
    assert_eq!(
        delay_before_retry(3, 150, Some(Duration::from_millis(10)), 1.0),
        Duration::from_millis(1_200)
    );
    assert_eq!(delay_before_retry(0, 0, None, 0.7), Duration::ZERO);
}

#[test]
fn jitter_spreads_the_delay_over_its_upper_half_and_stays_bounded() {
    use super::retry::{jittered, random_unit};
    let delay = Duration::from_millis(1_000);
    assert_eq!(jittered(delay, 0.0), Duration::from_millis(500));
    assert_eq!(jittered(delay, 1.0), delay);
    assert_eq!(jittered(delay, 0.5), Duration::from_millis(750));
    assert_eq!(jittered(delay, 7.0), delay, "out-of-range input is clamped");
    assert_eq!(jittered(delay, -3.0), Duration::from_millis(500));
    let draws: Vec<f64> = (0..200).map(|_| random_unit()).collect();
    assert!(
        draws.iter().all(|unit| (0.0..1.0).contains(unit)),
        "{draws:?}"
    );
    let distinct = draws
        .iter()
        .map(|unit| unit.to_bits())
        .collect::<std::collections::HashSet<_>>();
    assert!(
        distinct.len() > 150,
        "retries must not all pick the same delay"
    );
    // The backoff still doubles through the jitter: index 2 never undercuts index 0.
    for _ in 0..50 {
        assert!(
            delay_before_retry(2, 150, None, random_unit())
                >= delay_before_retry(0, 150, None, 1.0)
        );
    }
}

#[test]
fn status_errors_carry_the_retry_after_hint() {
    let err = ProviderError::Status {
        status: 429,
        message: "slow down".to_string(),
        retry_after: Some(Duration::from_secs(3)),
    };
    assert_eq!(err.retry_after(), Some(Duration::from_secs(3)));
    assert_eq!(classify_error(&err), FailureKind::Transient);
    assert_eq!(err.to_string(), "API error: HTTP 429: slow down");
    assert_eq!(io_error("x").retry_after(), None);
}

#[test]
fn degenerate_plans_never_divide_by_zero() {
    for (keys, bases) in [(0, 0), (0, 2), (2, 0)] {
        let mut plan = RetryPlan::new(keys, bases, 3);
        assert_eq!(plan.next_target(), None);
        assert_eq!(plan.total_capacity(), 0);
        plan.start_at_key(1);
        assert!(!plan.advance(0, 0, FailureKind::Transient));
    }
}

// --- key rotation against a loopback gateway ----------------------------------------------------

mod rotation {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::{ChatMessage, HarnessMode, Role};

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
            opengateway_keys: keys.iter().map(|key| (*key).to_string()).collect(),
            opengateway_bases: vec![base.to_string()],
            anthropic_keys: Vec::new(),
            anthropic_base: "https://api.anthropic.com".to_string(),
            gemini_keys: Vec::new(),
            gemini_base: "https://generativelanguage.googleapis.com".to_string(),
            codex_path: None,
            acp_agents: Vec::new(),
            claude_path: None,
            agent: new_agent(|config| config.timeout_global(Some(Duration::from_secs(60)))),
            stream_agent: streaming_agent(),
            preferred_key: AtomicUsize::new(0),
            rejected_keys: keys.iter().map(|_| AtomicBool::new(false)).collect(),
            retry_base_ms: 0,
            breaker: breaker::Breaker::default(),
        }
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

    fn send(registry: &ProviderRegistry) -> (Result<(), ProviderError>, Vec<ChatEvent>) {
        let mut events = Vec::new();
        let result = registry.send(&request(), &mut |event| events.push(event));
        (result, events)
    }

    fn tokens(seen: &Mutex<Vec<String>>) -> Vec<String> {
        seen.lock().map(|log| log.clone()).unwrap_or_default()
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
            ChatEvent::Error(message) => Some(message.clone()),
            _ => None,
        });
        assert!(
            text.as_deref()
                .is_some_and(|m| m.contains("failing repeatedly") && m.contains("paused")),
            "{third:?} {text:?}"
        );
    }

    #[test]
    fn a_working_gateway_keeps_its_breaker_closed() {
        let (base, seen) = gateway();
        let registry = registry(&["good"], &base);
        for _ in 0..8 {
            assert!(send(&registry).0.is_ok());
        }
        assert_eq!(tokens(&seen).len(), 8);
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
            ChatEvent::Error(message) => Some(message.as_str()),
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
}

fn io_error(text: &'static str) -> ProviderError {
    ProviderError::Io {
        context: "test",
        source: std::io::Error::other(text),
    }
}

// --- survivors of `cargo mutants` on retry.rs ---

#[test]
fn http_statuses_classify_as_auth_transient_or_permanent() {
    use super::retry::{FailureKind, classify_error};
    let status = |code| {
        classify_error(&ProviderError::Status {
            status: code,
            message: String::new(),
            retry_after: None,
        })
    };
    for code in [401, 403] {
        assert_eq!(status(code), FailureKind::Auth, "{code}");
    }
    for code in [408, 425, 429, 500, 502, 503, 599] {
        assert_eq!(status(code), FailureKind::Transient, "{code}");
    }
    for code in [400, 404, 409, 410, 422, 499, 301, 600] {
        assert_eq!(status(code), FailureKind::Permanent, "{code}");
    }
}

#[test]
fn sleeping_waits_the_full_time_and_stops_early_on_cancel() {
    use super::retry::sleep_with_cancel;
    let cancel = AtomicBool::new(false);
    let started = std::time::Instant::now();
    assert!(
        sleep_with_cancel(Duration::from_millis(120), &cancel),
        "an undisturbed sleep reports completion"
    );
    assert!(
        started.elapsed() >= Duration::from_millis(120),
        "slept {:?}",
        started.elapsed()
    );
    assert!(sleep_with_cancel(Duration::ZERO, &cancel));
    // Cancelled before: returns false at once.
    cancel.store(true, Ordering::Relaxed);
    let started = std::time::Instant::now();
    assert!(!sleep_with_cancel(Duration::from_secs(30), &cancel));
    assert!(
        !sleep_with_cancel(Duration::ZERO, &cancel),
        "a cancelled request is cancelled even with no wait left"
    );
    assert!(started.elapsed() < Duration::from_secs(1));
    // Cancelled while sleeping.
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let flag = std::sync::Arc::clone(&cancel);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        flag.store(true, Ordering::Relaxed);
    });
    let started = std::time::Instant::now();
    assert!(!sleep_with_cancel(Duration::from_secs(30), &cancel));
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn the_plan_capacity_and_round_robin_wrap_follow_keys_bases_and_attempts() {
    let mut plan = RetryPlan::new(2, 3, 4);
    assert_eq!(plan.total_capacity(), 2 * 3 * 4);
    assert_eq!(RetryPlan::new(0, 3, 4).total_capacity(), 0);
    // After a transient failure of the last (key, base) pair the cursor wraps to the first.
    plan.start_at_key(1);
    assert_eq!(plan.next_target(), Some((1, 0)));
    assert!(plan.advance(1, 2, FailureKind::Transient));
    assert_eq!(
        plan.next_target(),
        Some((0, 0)),
        "wrapped around, not past the end"
    );
    assert_eq!(plan.attempt_count(1, 2), 1);
}
