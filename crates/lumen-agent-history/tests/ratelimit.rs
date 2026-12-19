#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use common::{fixture_home, golden_dir};
use lumen_agent_history::ratelimit::{
    HttpGet, HttpResponse, ProviderLimits, RateWindow, is_stale, next_poll_at, parse_claude_usage,
    parse_codex_headers, parse_codex_usage,
};
use lumen_agent_history::{
    CLAUDE_USAGE_URL, CODEX_USAGE_URL, fetch_claude_limits, fetch_codex_limits,
    read_claude_credentials, read_codex_credentials,
};

struct Recorded {
    url: String,
    headers: Vec<(String, String)>,
}

/// Test transport that forwards any request to a local fake HTTP server, recording the real URL
/// and headers the production fetcher built.
struct LocalHttp {
    addr: String,
    recorded: Arc<Mutex<Vec<Recorded>>>,
}

impl HttpGet for LocalHttp {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, String> {
        self.recorded.lock().expect("lock").push(Recorded {
            url: url.to_owned(),
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        });
        let mut stream = std::net::TcpStream::connect(&self.addr).map_err(|err| err.to_string())?;
        let mut request = format!("GET /usage HTTP/1.1\r\nHost: {}\r\n", self.addr);
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("Connection: close\r\n\r\n");
        stream
            .write_all(request.as_bytes())
            .map_err(|err| err.to_string())?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|err| err.to_string())?;
        parse_http_response(&raw)
    }
}

fn parse_http_response(raw: &[u8]) -> Result<HttpResponse, String> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("malformed response")?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or("missing status")?;
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect();
    Ok(HttpResponse {
        status,
        headers,
        body: body.to_owned(),
    })
}

fn serve_once(
    status: &'static str,
    headers: &'static str,
    body: String,
) -> (String, Arc<Mutex<Vec<Recorded>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&recorded);
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0_u8; 4096];
            let mut raw = Vec::new();
            loop {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        raw.extend_from_slice(&buf[..read]);
                        if raw.windows(4).any(|window| window == b"\r\n\r\n") {
                            break;
                        }
                    }
                }
            }
            let text = String::from_utf8_lossy(&raw);
            if let Some((head, _)) = text.split_once("\r\n\r\n") {
                let mut lines = head.split("\r\n");
                let request_line = lines.next().unwrap_or("");
                let path = request_line.split_whitespace().nth(1).unwrap_or("/");
                let headers: Vec<(String, String)> = lines
                    .filter_map(|line| line.split_once(':'))
                    .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
                    .collect();
                captured.lock().expect("lock").push(Recorded {
                    url: format!("server:{path}"),
                    headers,
                });
            }
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (addr, recorded)
}

#[test]
fn claude_usage_parses_documented_response() {
    let body =
        std::fs::read_to_string(golden_dir().join("claude-usage-response.json")).expect("fixture");
    let limits = parse_claude_usage(&body, Some("max".to_owned()), 1000).expect("parses");
    assert_eq!(limits.provider, "claude");
    assert_eq!(limits.plan.as_deref(), Some("max"));
    assert_eq!(limits.windows.len(), 2);
    assert_eq!(limits.windows[0].id, "five_hour");
    assert_eq!(limits.windows[0].window_minutes, Some(300));
    assert!((limits.windows[0].used_percent - 42.5).abs() < 1e-9);
    assert_eq!(limits.windows[0].resets_at, Some(1_797_778_800));
    assert_eq!(limits.windows[1].id, "seven_day");
    assert_eq!(limits.windows[1].resets_at, Some(1_798_070_400));
    let chip = limits.chip();
    assert!((chip.used_percent.unwrap_or(0.0) - 81.0).abs() < 1e-9);
    assert!(chip.warning);
    assert_eq!(chip.text, "81%");
    assert_eq!(chip.soonest_reset, Some(1_797_778_800));
}

#[test]
fn codex_usage_parses_documented_response_and_headers() {
    let body =
        std::fs::read_to_string(golden_dir().join("codex-usage-response.json")).expect("fixture");
    let limits = parse_codex_usage(&body, 2000).expect("parses");
    assert_eq!(limits.plan.as_deref(), Some("plus"));
    assert_eq!(limits.windows.len(), 2);
    assert_eq!(limits.windows[0].name, "5h");
    assert_eq!(limits.windows[1].name, "7d");
    assert_eq!(limits.windows[0].resets_at, Some(1_797_775_200));
    assert_eq!(limits.credits.as_deref(), Some("12.50"));
    let chip = limits.chip();
    assert!((chip.remaining_percent.unwrap_or(0.0) - 36.0).abs() < 1e-9);
    assert!(!chip.warning);

    let headers = vec![
        ("x-codex-primary-used-percent".to_owned(), "85".to_owned()),
        (
            "x-codex-primary-window-minutes".to_owned(),
            "300".to_owned(),
        ),
        (
            "x-codex-primary-reset-at".to_owned(),
            "1797775200".to_owned(),
        ),
        ("x-codex-secondary-used-percent".to_owned(), "20".to_owned()),
        (
            "x-codex-secondary-window-minutes".to_owned(),
            "10080".to_owned(),
        ),
    ];
    let from_headers = parse_codex_headers(&headers, 3000).expect("headers parse");
    assert_eq!(from_headers.windows.len(), 2);
    assert_eq!(from_headers.source, "headers");
    assert!(from_headers.chip().warning);
}

#[test]
fn claude_fetch_uses_stored_credentials_against_local_server() {
    let home = fixture_home();
    let creds = read_claude_credentials(&home).expect("fixture creds");
    assert!(creds.has_token());
    assert!(!format!("{creds:?}").contains("fixture-claude-token"));
    let body =
        std::fs::read_to_string(golden_dir().join("claude-usage-response.json")).expect("fixture");
    let (addr, recorded) = serve_once("200 OK", "", body);
    let http = LocalHttp {
        addr,
        recorded: Arc::clone(&recorded),
    };
    let limits = fetch_claude_limits(&http, &creds, 1_000);
    assert_eq!(limits.status, "ok");
    assert_eq!(limits.source, "oauth");
    assert_eq!(limits.windows.len(), 2);
    {
        let calls = recorded.lock().expect("lock");
        assert_eq!(calls[0].url, CLAUDE_USAGE_URL);
        let auth = calls[0]
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            .map(|(_, value)| value.as_str());
        assert_eq!(auth, Some("Bearer fixture-claude-token"));
        let beta = calls[0]
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("anthropic-beta"))
            .map(|(_, value)| value.as_str());
        assert_eq!(beta, Some("oauth-2025-04-20"));
        assert!(calls.iter().any(|request| request.url == "server:/usage"));
    }
}

#[test]
fn codex_fetch_sends_account_header_and_parses_local_response() {
    let home = fixture_home();
    let creds = read_codex_credentials(&home).expect("fixture creds");
    assert!(!format!("{creds:?}").contains("fixture-codex-token"));
    let body =
        std::fs::read_to_string(golden_dir().join("codex-usage-response.json")).expect("fixture");
    let (addr, recorded) = serve_once("200 OK", "", body);
    let http = LocalHttp {
        addr,
        recorded: Arc::clone(&recorded),
    };
    let limits = fetch_codex_limits(&http, &creds, 2_000);
    assert_eq!(limits.status, "ok");
    assert_eq!(limits.source, "web");
    assert_eq!(limits.plan.as_deref(), Some("plus"));
    let calls = recorded.lock().expect("lock");
    assert_eq!(calls[0].url, CODEX_USAGE_URL);
    assert!(calls[0].headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("ChatGPT-Account-Id") && value == "acct-fixture"
    }));
    assert!(
        calls[0]
            .headers
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("authorization")
                && value == "Bearer fixture-codex-token")
    );
}

#[test]
fn errors_are_classified_without_leaking_tokens() {
    let home = fixture_home();
    let claude = read_claude_credentials(&home).expect("creds");
    let (addr, recorded) = serve_once("401 Unauthorized", "", "{}".to_owned());
    let http = LocalHttp { addr, recorded };
    let limits = fetch_claude_limits(&http, &claude, 10);
    assert_eq!(limits.status, "error");
    assert_eq!(limits.failure_kind.as_deref(), Some("stale-token"));
    assert!(
        !limits
            .error
            .as_deref()
            .unwrap_or("")
            .contains("fixture-claude-token")
    );

    let (addr, recorded) = serve_once(
        "429 Too Many Requests",
        "Retry-After: 120\r\n",
        "{}".to_owned(),
    );
    let http = LocalHttp { addr, recorded };
    let limits = fetch_claude_limits(&http, &claude, 10);
    assert_eq!(limits.failure_kind.as_deref(), Some("rate-limited"));
    assert_eq!(limits.retry_at, Some(130));
    assert_eq!(next_poll_at(&limits, None), 130);
    assert!(!is_stale(&limits, 100, true));
    assert!(!is_stale(&limits, 140, false));
    assert!(is_stale(&limits, 310, false));

    let (addr, recorded) = serve_once("500 Server Error", "", "{}".to_owned());
    let http = LocalHttp { addr, recorded };
    let codex = read_codex_credentials(&home).expect("creds");
    let limits = fetch_codex_limits(&http, &codex, 10);
    assert_eq!(limits.failure_kind.as_deref(), Some("server"));
}

#[test]
fn missing_credentials_file_is_reported_without_failure_message_leak() {
    let temp = common::TempDir::new("ratelimit-home");
    assert!(read_claude_credentials(temp.path()).is_err());
    assert!(read_codex_credentials(temp.path()).is_err());
    let creds = lumen_agent_history::OAuthCredentials::default();
    let limits = fetch_claude_limits(
        &LocalHttp {
            addr: String::new(),
            recorded: Arc::new(Mutex::new(Vec::new())),
        },
        &creds,
        5,
    );
    assert_eq!(limits.failure_kind.as_deref(), Some("missing-credentials"));
}

#[test]
fn stale_window_math() {
    let window = RateWindow {
        id: "five_hour".to_owned(),
        name: "5h".to_owned(),
        used_percent: 120.0,
        window_minutes: Some(300),
        resets_at: None,
    };
    assert_eq!(window.remaining_percent(), 0.0);
    let parsed: ProviderLimits = serde_json::from_str(
        r#"{"provider":"claude","plan":null,"windows":[],"updated_at":100,"status":"ok","error":null,"failure_kind":null,"retry_at":null,"source":"oauth","credits":null}"#,
    )
    .expect("serde roundtrip");
    assert!(!is_stale(&parsed, 100 + 299, false));
    assert!(is_stale(&parsed, 100 + 300, true));
    assert!(!is_stale(&parsed, 100 + 899, false));
    assert!(is_stale(&parsed, 100 + 900, false));
}
