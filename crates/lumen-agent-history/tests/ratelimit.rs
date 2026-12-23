#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod common;

use std::io::{Read, Write};
use std::net::TcpListener;

use common::{fixture_home, golden_dir};
use lumen_agent_history::ratelimit::{
    HttpGet, HttpResponse, is_stale, next_poll_at, parse_claude_usage, parse_codex_headers,
    parse_codex_usage,
};
use lumen_agent_history::{
    fetch_claude_limits, fetch_codex_limits, read_claude_credentials, read_codex_credentials,
};

/// Test transport that forwards any request to a local fake HTTP server, recording the real URL
/// and headers the production fetcher built.
struct LocalHttp {
    addr: String,
}

impl HttpGet for LocalHttp {
    fn get(&self, _url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, String> {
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

fn serve_once(status: &'static str, headers: &'static str, body: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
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
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    addr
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
fn errors_are_classified_without_leaking_tokens() {
    let home = fixture_home();
    let claude = read_claude_credentials(&home).expect("creds");
    let addr = serve_once("401 Unauthorized", "", "{}".to_owned());
    let http = LocalHttp { addr };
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

    let addr = serve_once(
        "429 Too Many Requests",
        "Retry-After: 120\r\n",
        "{}".to_owned(),
    );
    let http = LocalHttp { addr };
    let limits = fetch_claude_limits(&http, &claude, 10);
    assert_eq!(limits.failure_kind.as_deref(), Some("rate-limited"));
    assert_eq!(limits.retry_at, Some(130));
    assert_eq!(next_poll_at(&limits, None), 130);
    assert!(!is_stale(&limits, 100, true));
    assert!(!is_stale(&limits, 140, false));
    assert!(is_stale(&limits, 310, false));

    let addr = serve_once("500 Server Error", "", "{}".to_owned());
    let http = LocalHttp { addr };
    let codex = read_codex_credentials(&home).expect("creds");
    let limits = fetch_codex_limits(&http, &codex, 10);
    assert_eq!(limits.failure_kind.as_deref(), Some("server"));
}

#[test]
fn claude_login_comes_from_the_keychain_of_the_active_account() {
    let dir = std::env::temp_dir().join(format!("lumen-claude-login-{}", std::process::id()));
    let managed = dir.join("managed");
    std::fs::create_dir_all(&managed).unwrap();
    let json = |token: &str| format!("{{\"claudeAiOauth\":{{\"accessToken\":\"{token}\"}}}}");
    let asked = std::cell::RefCell::new(Vec::new());
    let keychain = |service: &str| {
        asked.borrow_mut().push(service.to_owned());
        service
            .ends_with("Claude Code-credentials")
            .then(|| json("from-keychain"))
    };
    let login = lumen_agent_history::read_claude_login(&dir, None, &keychain).unwrap();
    assert!(login.has_token());
    // A managed account has its own item and never falls back to the default login.
    assert!(lumen_agent_history::read_claude_login(&dir, Some(&managed), &keychain).is_err());
    let service = lumen_agent_history::claude_keychain_service(Some(&managed));
    assert!(service.starts_with("Claude Code-credentials-"));
    assert_eq!(service.len(), "Claude Code-credentials-".len() + 8);
    assert_eq!(asked.borrow()[1], service);
    // Without a Keychain item the folder's own file is read.
    std::fs::write(managed.join(".credentials.json"), json("from-file")).unwrap();
    assert!(lumen_agent_history::read_claude_login(&dir, Some(&managed), &|_| None).is_ok());
    std::fs::remove_dir_all(&dir).ok();
}
