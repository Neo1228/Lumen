//! Provider-side token counting endpoints:
//! Anthropic `POST /v1/messages/count_tokens` and Gemini `POST ...:countTokens`.
//!
//! Calls are synchronous and bounded (connect timeout, total timeout, input cap, response cap);
//! callers schedule them off the UI thread and cache results.

use std::time::Duration;

use serde_json::{Value, json};

use super::TokenError;
use crate::types::Role;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// Largest prompt text sent to a remote count endpoint.
const MAX_INPUT_BYTES: usize = 512 * 1024;
/// Largest response body read from a count endpoint.
const MAX_RESPONSE_BYTES: u64 = 64 * 1024;
const ANTHROPIC_VERSION: &str = "2023-06-01";

/// True when `provider` has a count endpoint and a configured API key.
pub fn provider_count_available(provider: &str) -> bool {
    matches!(provider, "anthropic" | "gemini")
        && !crate::config::direct_api_keys(provider).is_empty()
}

/// Count via the configured provider endpoint using the first configured key.
pub fn count_remote_provider(
    provider: &str,
    model: &str,
    system: &str,
    messages: &[(Role, String)],
) -> Result<usize, TokenError> {
    let keys = crate::config::direct_api_keys(provider);
    let key = keys
        .first()
        .ok_or_else(|| TokenError::new("no API key configured for remote token counting"))?;
    let base = crate::config::direct_api_base(provider);
    let agent = crate::http::new_agent(|config| {
        config
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(REQUEST_TIMEOUT))
    });
    match provider {
        "anthropic" => count_anthropic_at(&agent, &base, key, model, system, messages),
        "gemini" => count_gemini_at(&agent, &base, key, model, system, messages),
        _ => Err(TokenError::new(format!(
            "provider {provider} has no token count endpoint"
        ))),
    }
}

fn check_input_size(system: &str, messages: &[(Role, String)]) -> Result<(), TokenError> {
    let total = messages.iter().fold(system.len(), |sum, (_, content)| {
        sum.saturating_add(content.len())
    });
    if total > MAX_INPUT_BYTES {
        return Err(TokenError::new(format!(
            "prompt text exceeds {MAX_INPUT_BYTES} bytes for remote token counting"
        )));
    }
    Ok(())
}

fn read_response(resp: &mut ureq::http::Response<ureq::Body>) -> Result<Value, TokenError> {
    let status = resp.status().as_u16();
    let text = crate::http::read_body_text(resp, MAX_RESPONSE_BYTES)
        .map_err(|err| TokenError::new(format!("token count response read failed: {err}")))?;
    if !(200..300).contains(&status) {
        return Err(TokenError::new(format!(
            "token count returned HTTP {status}: {}",
            crate::wire::extract_api_error(&text)
        )));
    }
    serde_json::from_str(&text)
        .map_err(|err| TokenError::new(format!("token count response is not JSON: {err}")))
}

/// Anthropic `POST {base}/v1/messages/count_tokens`; response field `input_tokens`.
pub(crate) fn count_anthropic_at(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    model: &str,
    system: &str,
    messages: &[(Role, String)],
) -> Result<usize, TokenError> {
    check_input_size(system, messages)?;
    let mut wire = Vec::new();
    let mut system_parts: Vec<String> = Vec::new();
    if !system.trim().is_empty() {
        system_parts.push(system.to_string());
    }
    for (role, content) in messages {
        match role {
            Role::System => {
                if !content.trim().is_empty() {
                    system_parts.push(content.clone());
                }
            }
            Role::User | Role::Assistant => {
                if content.trim().is_empty() {
                    continue;
                }
                wire.push(json!({
                    "role": if *role == Role::User { "user" } else { "assistant" },
                    "content": content,
                }));
            }
        }
    }
    if wire.is_empty() {
        return Err(TokenError::new("no user or assistant messages to count"));
    }
    let mut body = json!({"model": model, "messages": wire});
    if !system_parts.is_empty() {
        body["system"] = json!(system_parts.join("\n\n"));
    }
    let url = format!("{}/v1/messages/count_tokens", base.trim_end_matches('/'));
    let mut resp = agent
        .post(&url)
        .header("x-api-key", key)
        .header("anthropic-version", ANTHROPIC_VERSION)
        .header("Content-Type", "application/json")
        .send_json(&body)
        .map_err(|err| TokenError::new(format!("token count request failed: {err}")))?;
    let value = read_response(&mut resp)?;
    value
        .get("input_tokens")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .ok_or_else(|| TokenError::new("count_tokens response has no input_tokens"))
}

/// Gemini `POST {base}/v1beta/models/{model}:countTokens`; response field `totalTokens`.
pub(crate) fn count_gemini_at(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    model: &str,
    system: &str,
    messages: &[(Role, String)],
) -> Result<usize, TokenError> {
    check_input_size(system, messages)?;
    let mut contents = Vec::new();
    let mut system_parts: Vec<String> = Vec::new();
    if !system.trim().is_empty() {
        system_parts.push(system.to_string());
    }
    for (role, content) in messages {
        match role {
            Role::System => {
                if !content.trim().is_empty() {
                    system_parts.push(content.clone());
                }
            }
            Role::User | Role::Assistant => {
                if content.trim().is_empty() {
                    continue;
                }
                let wire_role = if *role == Role::User { "user" } else { "model" };
                contents.push(json!({"role": wire_role, "parts": [{"text": content}]}));
            }
        }
    }
    if contents.is_empty() {
        return Err(TokenError::new("no user or assistant messages to count"));
    }
    let mut body = json!({"contents": contents});
    if !system_parts.is_empty() {
        body["systemInstruction"] = json!({"parts": [{"text": system_parts.join("\n\n")}]});
    }
    let model_path = model.trim_start_matches("models/");
    let url = format!(
        "{}/v1beta/models/{}:countTokens",
        base.trim_end_matches('/'),
        percent_encode_path(model_path)
    );
    let mut resp = agent
        .post(&url)
        .header("x-goog-api-key", key)
        .header("Content-Type", "application/json")
        .send_json(&body)
        .map_err(|err| TokenError::new(format!("token count request failed: {err}")))?;
    let value = read_response(&mut resp)?;
    value
        .get("totalTokens")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .ok_or_else(|| TokenError::new("countTokens response has no totalTokens"))
}

fn percent_encode_path(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::mpsc;

    struct Captured {
        head: String,
        body: Value,
    }

    fn serve_once(status: &str, payload: String) -> (String, mpsc::Receiver<Captured>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        let status = status.to_string();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
            let mut raw = Vec::new();
            let mut chunk = [0u8; 4096];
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
                return;
            };
            let head = String::from_utf8_lossy(&raw[..header_end]).into_owned();
            let len = head
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            while raw.len() < header_end + len {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => raw.extend_from_slice(&chunk[..n]),
                }
            }
            let body = serde_json::from_slice(raw.get(header_end..header_end + len).unwrap_or(&[]))
                .unwrap_or(Value::Null);
            let _ = tx.send(Captured { head, body });
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        (format!("http://127.0.0.1:{port}"), rx)
    }

    fn agent() -> ureq::Agent {
        crate::http::new_agent(|c| {
            c.timeout_connect(Some(Duration::from_secs(3)))
                .timeout_global(Some(Duration::from_secs(5)))
        })
    }

    fn messages() -> Vec<(Role, String)> {
        vec![
            (Role::User, "Hello, Claude".to_string()),
            (Role::Assistant, "Hi".to_string()),
            (Role::User, "Count me".to_string()),
        ]
    }

    #[test]
    fn anthropic_count_posts_the_messages_shape_and_reads_input_tokens() {
        let (base, rx) = serve_once("200 OK", json!({"input_tokens": 42}).to_string());
        let count = count_anthropic_at(
            &agent(),
            &base,
            "sk-ant-test",
            "claude-sonnet-4-5",
            "Be brief.",
            &messages(),
        )
        .unwrap();
        assert_eq!(count, 42);
        let captured = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(captured.head.starts_with("POST /v1/messages/count_tokens "));
        let lower = captured.head.to_ascii_lowercase();
        assert!(
            lower.contains("x-api-key: sk-ant-test"),
            "{}",
            captured.head
        );
        assert!(lower.contains("anthropic-version: 2023-06-01"));
        assert_eq!(captured.body["model"], "claude-sonnet-4-5");
        assert_eq!(captured.body["system"], "Be brief.");
        assert_eq!(captured.body["messages"][0]["role"], "user");
        assert_eq!(captured.body["messages"][0]["content"], "Hello, Claude");
        assert_eq!(captured.body["messages"][2]["content"], "Count me");
    }

    #[test]
    fn gemini_count_posts_contents_and_reads_total_tokens() {
        let (base, rx) = serve_once("200 OK", json!({"totalTokens": 17}).to_string());
        let count = count_gemini_at(
            &agent(),
            &base,
            "gm-test",
            "gemini-2.5-flash",
            "System text",
            &messages(),
        )
        .unwrap();
        assert_eq!(count, 17);
        let captured = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            captured
                .head
                .starts_with("POST /v1beta/models/gemini-2.5-flash:countTokens "),
            "{}",
            captured.head
        );
        let lower = captured.head.to_ascii_lowercase();
        assert!(
            lower.contains("x-goog-api-key: gm-test"),
            "{}",
            captured.head
        );
        assert_eq!(captured.body["contents"][0]["role"], "user");
        assert_eq!(
            captured.body["contents"][0]["parts"][0]["text"],
            "Hello, Claude"
        );
        assert_eq!(captured.body["contents"][1]["role"], "model");
        assert_eq!(
            captured.body["systemInstruction"]["parts"][0]["text"],
            "System text"
        );
    }

    #[test]
    fn endpoint_errors_and_missing_fields_are_reported() {
        let (base, _rx) = serve_once(
            "429 Too Many Requests",
            json!({"error": {"message": "rate limited"}}).to_string(),
        );
        let err = count_anthropic_at(&agent(), &base, "k", "claude-sonnet-4-5", "", &messages())
            .unwrap_err();
        assert!(err.to_string().contains("HTTP 429"), "{err}");

        let (base, _rx) = serve_once("200 OK", json!({"unexpected": 1}).to_string());
        let err =
            count_gemini_at(&agent(), &base, "k", "gemini-2.5-flash", "", &messages()).unwrap_err();
        assert!(err.to_string().contains("totalTokens"), "{err}");
    }

    #[test]
    fn empty_or_oversized_inputs_are_rejected_before_any_request() {
        let err = count_anthropic_at(
            &agent(),
            "http://127.0.0.1:9",
            "k",
            "claude-sonnet-4-5",
            "",
            &[(Role::User, "   ".into())],
        )
        .unwrap_err();
        assert!(err.to_string().contains("no user or assistant"), "{err}");
        let huge = vec![(Role::User, "x".repeat(MAX_INPUT_BYTES + 1))];
        let err = count_gemini_at(
            &agent(),
            "http://127.0.0.1:9",
            "k",
            "gemini-2.5-flash",
            "",
            &huge,
        )
        .unwrap_err();
        assert!(err.to_string().contains("exceeds"), "{err}");
    }
}
