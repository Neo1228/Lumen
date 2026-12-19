//! `web_fetch` tool: fetch a public `http(s)` URL and return readable text.
//!
//! Every hop (initial URL and each redirect) is validated with
//! [`lumen_common::web_policy::validate_url`]: only `http`/`https`, no URL credentials, and the
//! host must resolve to public addresses only. Redirects are followed manually (limit
//! [`FetchLimits::max_redirects`]) so a redirect to loopback/private space is refused. Bodies are
//! capped in bytes, time and characters; non-text content types are refused.

use lumen_common::web_policy::{
    FetchLimits, ValidatedUrl, extract_readable, is_html_type, readable_content_type,
    resolve_redirect, split_url, truncate_chars, validate_url_with,
};
use serde_json::Value;
use std::io::Read;
use std::net::{SocketAddr, ToSocketAddrs};

use crate::config::truncate_chars as truncate_message;
use crate::http::pinned_agent;
use crate::native::defs::arg_str;
use crate::native::fs_tools::ToolOutcome;

/// Longest error message shown in a tool result.
const MESSAGE_CHARS: usize = 400;
/// Longest URL accepted before any parsing.
const MAX_URL_BYTES: usize = 4096;

/// Result of one successful fetch, ready to show to the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FetchOutcome {
    pub(crate) final_url: String,
    pub(crate) content_type: String,
    pub(crate) title: Option<String>,
    pub(crate) text: String,
    pub(crate) truncated: bool,
}

/// Run the tool over JSON arguments.
pub(super) fn tool_web_fetch(args: &Value) -> ToolOutcome {
    let Some(url) = arg_str(args, "url")
        .map(str::trim)
        .filter(|url| !url.is_empty())
    else {
        return ToolOutcome::Error("web_fetch requires a url".to_string());
    };
    if url.len() > MAX_URL_BYTES {
        return ToolOutcome::Error(format!("web_fetch url exceeds {MAX_URL_BYTES} bytes"));
    }
    match fetch(url, FetchLimits::default(), false) {
        Ok(outcome) => ToolOutcome::Done(format_outcome(&outcome)),
        Err(err) => ToolOutcome::Error(truncate_message(&err, MESSAGE_CHARS)),
    }
}

fn format_outcome(outcome: &FetchOutcome) -> String {
    let mut out = String::new();
    if let Some(title) = &outcome.title {
        out.push_str(&format!("Title: {title}\n"));
    }
    out.push_str(&format!(
        "URL: {}\nContent-Type: {}\n\n",
        outcome.final_url, outcome.content_type
    ));
    out.push_str(&outcome.text);
    if outcome.truncated {
        out.push_str("\n\n[response truncated at the size or length limit]");
    }
    out
}

/// Resolver seam: host + port to candidate addresses. Production uses the system resolver;
/// tests inject a deterministic table to exercise rebinding.
type ResolverFn<'a> = dyn Fn(&str, u16) -> Result<Vec<SocketAddr>, String> + 'a;

fn system_resolve(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    (host, port)
        .to_socket_addrs()
        .map(|addrs| addrs.collect())
        .map_err(|err| format!("could not resolve host '{host}': {err}"))
}

/// Fetch `url` with the strict policy. `allow_loopback` exists only for loopback fake-server
/// tests inside this crate; production callers always pass `false`.
pub(crate) fn fetch(
    url: &str,
    limits: FetchLimits,
    allow_loopback: bool,
) -> Result<FetchOutcome, String> {
    fetch_with_resolver(url, limits, allow_loopback, &system_resolve)
}

/// [`fetch`] with an explicit resolver, used by tests to simulate DNS rebinding.
fn fetch_with_resolver(
    url: &str,
    limits: FetchLimits,
    allow_loopback: bool,
    resolver: &ResolverFn<'_>,
) -> Result<FetchOutcome, String> {
    let mut current = url.trim().to_string();
    for hop in 0..=limits.max_redirects {
        let validated = policy_check(&current, allow_loopback, resolver)?;
        let checked = validated.normalized.clone();
        // Connect only to the addresses that passed the policy: the resolver is not consulted a
        // second time, so a DNS server that changes its answer after validation cannot redirect us.
        let agent = pinned_agent(
            |config| {
                config
                    .timeout_global(Some(limits.timeout))
                    .timeout_connect(Some(limits.connect_timeout))
                    .max_redirects(0)
            },
            &validated.addrs,
        );
        let mut resp = agent
            .get(&checked)
            .header("User-Agent", "lumen-web-fetch/1.0")
            .header(
                "Accept",
                "text/html, text/plain;q=0.9, text/markdown;q=0.9, application/json;q=0.8",
            )
            .call()
            .map_err(|err| format!("request failed: {err}"))?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let Some(location) = resp
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
            else {
                return Err(format!("HTTP {status} redirect without a Location header"));
            };
            if hop >= limits.max_redirects {
                return Err(format!(
                    "too many redirects (limit {})",
                    limits.max_redirects
                ));
            }
            current = resolve_redirect(&checked, location)?;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {status} fetching {checked}"));
        }
        let content_type = resp
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .trim()
            .to_string();
        if content_type.is_empty() {
            return Err("response has no Content-Type header".to_string());
        }
        if !readable_content_type(&content_type) {
            let mime = content_type.split(';').next().unwrap_or("").trim();
            return Err(format!(
                "unsupported content type '{mime}': only readable text types are fetched"
            ));
        }
        if let Some(length) = resp
            .headers()
            .get("content-length")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
            && length > limits.max_bytes
        {
            return Err(format!(
                "response is {length} bytes, over the {} byte limit",
                limits.max_bytes
            ));
        }
        let mut bytes = Vec::new();
        resp.body_mut()
            .as_reader()
            .take(limits.max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|err| format!("failed to read response body: {err}"))?;
        let mut truncated = bytes.len() as u64 > limits.max_bytes;
        if truncated {
            bytes.truncate(limits.max_bytes as usize);
        }
        let body = String::from_utf8_lossy(&bytes);
        let (title, text) = if is_html_type(&content_type) {
            let (title, readable) = extract_readable(&body);
            (title, readable)
        } else {
            (None, body.trim().to_string())
        };
        let text = truncate_chars(&text, limits.max_chars);
        if text.chars().count() >= limits.max_chars {
            truncated = true;
        }
        return Ok(FetchOutcome {
            final_url: checked,
            content_type,
            title,
            text,
            truncated,
        });
    }
    Err("too many redirects".to_string())
}

fn policy_check(
    url: &str,
    allow_loopback: bool,
    resolver: &ResolverFn<'_>,
) -> Result<ValidatedUrl, String> {
    // One resolution per hop even when the loopback test override retries the check.
    let cached: std::cell::RefCell<Option<Result<Vec<SocketAddr>, String>>> =
        std::cell::RefCell::new(None);
    let resolve_once = |host: &str, port: u16| {
        if let Some(answer) = cached.borrow().as_ref() {
            return answer.clone();
        }
        let answer = resolver(host, port);
        *cached.borrow_mut() = Some(answer.clone());
        answer
    };
    match validate_url_with(url, &resolve_once) {
        Ok(validated) => Ok(validated),
        Err(err) if !allow_loopback => Err(err),
        Err(err) => loopback_validated(url, &resolve_once).ok_or(err),
    }
}

/// Loopback-only override for fake-server tests in this module: syntax still must be valid, and
/// only addresses that are all loopback may bypass the public-address check.
fn loopback_validated(url: &str, resolver: &ResolverFn<'_>) -> Option<ValidatedUrl> {
    let (scheme, host, port, target) = split_url(url).ok()?;
    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = port.unwrap_or(default_port);
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<SocketAddr> = if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        vec![SocketAddr::new(ip, port)]
    } else {
        resolver(&host, port).ok()?
    };
    if addrs.is_empty() || !addrs.iter().all(|addr| addr.ip().is_loopback()) {
        return None;
    }
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    let authority = if port == default_port {
        host_part
    } else {
        format!("{host_part}:{port}")
    };
    Some(ValidatedUrl {
        normalized: format!("{scheme}://{authority}{target}"),
        scheme,
        host,
        port,
        target,
        addrs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    /// Local fake server; each accepted connection runs one scripted reply and returns the request
    /// head on the channel. No real network leaves the host.
    fn fake_server(replies: Vec<String>) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for reply in replies {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut seen = Vec::new();
                let mut chunk = [0u8; 2048];
                while !String::from_utf8_lossy(&seen).contains("\r\n\r\n") {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => seen.extend_from_slice(&chunk[..n]),
                    }
                }
                let _ = tx.send(String::from_utf8_lossy(&seen).into_owned());
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{port}"), rx)
    }

    fn http_reply(status: &str, headers: &[(&str, &str)], body: &str) -> String {
        let mut out = format!("HTTP/1.1 {status}\r\n");
        for (name, value) in headers {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
        out.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ));
        out
    }

    fn test_limits() -> FetchLimits {
        FetchLimits {
            timeout: Duration::from_secs(5),
            connect_timeout: Duration::from_secs(5),
            ..FetchLimits::default()
        }
    }

    #[test]
    fn strict_fetch_refuses_loopback_and_private_targets() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hits_clone = std::sync::Arc::clone(&hits);
        std::thread::spawn(move || {
            // If a request ever reaches us the count rises; the strict policy must never connect.
            let _ = listener.set_nonblocking(true);
            std::thread::sleep(Duration::from_millis(400));
            while listener.accept().is_ok() {
                hits_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        });
        let targets = [
            format!("http://127.0.0.1:{port}/"),
            format!("http://localhost:{port}/"),
            format!("http://[::1]:{port}/"),
            format!("http://[::ffff:127.0.0.1]:{port}/"),
            "http://169.254.169.254/latest/meta-data/".to_string(),
            "http://10.0.0.1/".to_string(),
            "http://192.168.1.1/".to_string(),
            format!("http://2130706433:{port}/"),
            format!("http://0x7f000001:{port}/"),
            format!("http://0177.0.0.1:{port}/"),
            "file:///etc/passwd".to_string(),
            "gopher://127.0.0.1:6379/_INFO".to_string(),
            format!("http://user:pass@127.0.0.1:{port}/"),
        ];
        for url in targets {
            let err = fetch(&url, test_limits(), false).unwrap_err();
            assert!(
                err.contains("refused") || err.contains("unsupported scheme"),
                "{url}: {err}"
            );
        }
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn html_fetch_returns_readable_text_and_marks_truncation() {
        let html = "<html><head><title>Docs</title><script>evil()</script></head>\
                    <body><h1>Hello</h1><p>Readable &amp; clean.</p></body></html>";
        let (base, rx) = fake_server(vec![http_reply(
            "200 OK",
            &[("Content-Type", "text/html; charset=utf-8")],
            html,
        )]);
        let outcome = fetch(&format!("{base}/page"), test_limits(), true).unwrap();
        assert_eq!(outcome.title.as_deref(), Some("Docs"));
        assert!(outcome.text.contains("Hello"));
        assert!(outcome.text.contains("Readable & clean."));
        assert!(!outcome.text.contains("evil()"));
        let request = rx.recv().unwrap();
        assert!(request.starts_with("GET /page HTTP/1.1"), "{request}");
        assert!(
            request.to_ascii_lowercase().contains("host: 127.0.0.1"),
            "{request}"
        );
    }

    #[test]
    fn plain_text_and_json_are_returned_without_html_stripping() {
        let body = "{\"a\": 1, \"b\": \"<tag>\"}";
        let (base, _rx) = fake_server(vec![http_reply(
            "200 OK",
            &[("Content-Type", "application/json")],
            body,
        )]);
        let outcome = fetch(&format!("{base}/data"), test_limits(), true).unwrap();
        assert_eq!(outcome.title, None);
        assert_eq!(outcome.text, body);
    }

    #[test]
    fn binary_content_types_are_refused() {
        let (base, _rx) = fake_server(vec![http_reply(
            "200 OK",
            &[("Content-Type", "image/png")],
            "not really png",
        )]);
        let err = fetch(&format!("{base}/img.png"), test_limits(), true).unwrap_err();
        assert!(err.contains("unsupported content type"), "{err}");
    }

    #[test]
    fn response_body_over_the_cap_is_truncated_not_buffered_forever() {
        let body = "x".repeat(4096);
        let raw = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n{body}"
        );
        let (base, _rx) = fake_server(vec![raw]);
        let limits = FetchLimits {
            max_bytes: 1024,
            max_chars: 100_000,
            ..test_limits()
        };
        let outcome = fetch(&format!("{base}/big"), limits, true).unwrap();
        assert!(outcome.truncated);
        assert_eq!(outcome.text.len(), 1024);
    }

    #[test]
    fn redirect_to_a_private_address_is_refused_and_redirect_count_is_capped() {
        let (base, _rx) = fake_server(vec![http_reply(
            "302 Found",
            &[("Location", "http://169.254.169.254/latest/meta-data/")],
            "",
        )]);
        let err = fetch(&format!("{base}/start"), test_limits(), true).unwrap_err();
        assert!(err.contains("refused"), "{err}");

        // A self-redirect loop runs past the limit and stops.
        let (base, _rx) = fake_server(vec![
            http_reply("302 Found", &[("Location", "/again")], ""),
            http_reply("302 Found", &[("Location", "/again")], ""),
            http_reply("302 Found", &[("Location", "/again")], ""),
        ]);
        let limits = FetchLimits {
            max_redirects: 2,
            ..test_limits()
        };
        let err = fetch(&format!("{base}/loop"), limits, true).unwrap_err();
        assert!(err.contains("too many redirects"), "{err}");
    }

    #[test]
    fn a_valid_redirect_chain_is_followed_within_the_limit() {
        let (base, rx) = fake_server(vec![
            http_reply("301 Moved Permanently", &[("Location", "/final")], ""),
            http_reply(
                "200 OK",
                &[("Content-Type", "text/plain; charset=utf-8")],
                "arrived",
            ),
        ]);
        let outcome = fetch(&format!("{base}/start"), test_limits(), true).unwrap();
        assert_eq!(outcome.text, "arrived");
        assert!(outcome.final_url.ends_with("/final"));
        assert!(rx.recv().unwrap().starts_with("GET /start "));
    }

    #[test]
    fn non_success_status_is_reported() {
        let (base, _rx) = fake_server(vec![http_reply(
            "404 Not Found",
            &[("Content-Type", "text/plain")],
            "nope",
        )]);
        let err = fetch(&format!("{base}/missing"), test_limits(), true).unwrap_err();
        assert!(err.contains("HTTP 404"), "{err}");
    }

    #[test]
    fn validation_uses_the_pinned_resolver_answer_and_never_rebinds() {
        let (base, rx) = fake_server(vec![http_reply(
            "200 OK",
            &[("Content-Type", "text/plain; charset=utf-8")],
            "pinned",
        )]);
        let port: u16 = base
            .rsplit(':')
            .next()
            .unwrap()
            .trim_end_matches('/')
            .parse()
            .unwrap();
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let resolver = |host: &str, asked_port: u16| {
            assert_eq!(host, "rebind.test");
            assert_eq!(asked_port, port);
            let n = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 0 {
                // First answer is loopback and allowed by the test-only override.
                Ok(vec![SocketAddr::new(
                    std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
                    port,
                )])
            } else {
                // A rebinding DNS server would answer with a private address on any second lookup.
                Ok(vec![SocketAddr::new(
                    std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 1)),
                    port,
                )])
            }
        };
        let outcome = fetch_with_resolver(
            &format!("http://rebind.test:{port}/data"),
            test_limits(),
            true,
            &resolver,
        )
        .unwrap();
        assert_eq!(outcome.text, "pinned");
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "the resolver must run once per hop; the connection uses the validated address"
        );
        let request = rx.recv().unwrap();
        assert!(
            request
                .to_ascii_lowercase()
                .contains(&format!("host: rebind.test:{port}")),
            "the Host header keeps the original name: {request}"
        );
    }

    #[test]
    fn a_resolved_private_address_is_refused_before_any_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let resolver = |_host: &str, _port: u16| {
            Ok(vec![SocketAddr::new(
                std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
                port,
            )])
        };
        let err = fetch_with_resolver(
            &format!("http://rebind.test:{port}/"),
            test_limits(),
            false,
            &resolver,
        )
        .unwrap_err();
        assert!(err.contains("refused"), "{err}");
        match listener.accept() {
            Err(err) => assert_eq!(err.kind(), std::io::ErrorKind::WouldBlock),
            Ok(_) => panic!("a connection reached loopback"),
        }
    }

    #[test]
    fn oversized_url_is_rejected_by_the_tool() {
        let args = serde_json::json!({"url": format!("https://public.test/{}", "a".repeat(5000))});
        match tool_web_fetch(&args) {
            ToolOutcome::Error(message) => assert!(message.contains("exceeds")),
            _ => panic!("expected error"),
        }
    }
}
