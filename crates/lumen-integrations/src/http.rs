//! Shared HTTP plumbing: one agent builder/runner for forge clients and update checks, plus a
//! policy-checked readable fetch helper.

use std::io::Read;
use std::net::SocketAddr;
use std::time::Duration;

use lumen_common::web_policy::{
    FetchLimits, extract_readable, is_html_type, readable_content_type, resolve_redirect,
    truncate_chars, validate_url_with,
};
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::error::IntegrationsError;

/// Build an agent with the given global and connect timeouts.
pub(crate) fn agent(global: Duration, connect: Duration) -> ureq::Agent {
    ureq::Agent::new_with_config(
        lumen_common::net_proxy::apply(ureq::Agent::config_builder())
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .build(),
            )
            .http_status_as_error(false)
            .timeout_global(Some(global))
            .timeout_connect(Some(connect))
            .build(),
    )
}

/// Upper bound for any hosted HTTP response body (1 MiB).
pub(crate) const BODY_CAP: u64 = 1024 * 1024;

/// Read a response body as text, capped at [`BODY_CAP`].
pub(crate) fn read_text(
    resp: &mut ureq::http::Response<ureq::Body>,
) -> Result<String, ureq::Error> {
    resp.body_mut()
        .with_config()
        .limit(BODY_CAP)
        .read_to_string()
}

/// Resolve a request into its status and bounded body text.
pub(crate) fn finish(
    service: &str,
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, String), IntegrationsError> {
    let mut response = response
        .map_err(|err| IntegrationsError::Http(format!("{service} request failed: {err}")))?;
    let status = response.status().as_u16();
    let text = read_text(&mut response)
        .map_err(|err| IntegrationsError::Http(format!("failed to read response body: {err}")))?;
    Ok((status, text))
}

/// Whether a status code is in the 2xx range.
pub(crate) fn is_success(status: u16) -> bool {
    (200..300).contains(&status)
}

/// Fetch a public `http(s)` URL and return readable text under the strict outbound policy:
/// redirects are followed manually and every hop is re-validated, bodies are capped in bytes,
/// time and characters, and only readable content types are accepted.
pub fn fetch_readable_text(url: &str) -> Result<String, String> {
    fetch_with_limits(url, FetchLimits::default())
}

/// Resolver that answers with addresses already validated by [`validate_url_with`], so the
/// connection cannot be redirected by a second DNS answer.
#[derive(Debug)]
struct PinnedResolver {
    addrs: Vec<SocketAddr>,
}

impl Resolver for PinnedResolver {
    fn resolve(
        &self,
        _uri: &ureq::http::Uri,
        _config: &ureq::config::Config,
        _timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let mut out = self.empty();
        for addr in self.addrs.iter().take(16) {
            out.push(*addr);
        }
        if out.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(out)
    }
}

fn pinned_client(limits: FetchLimits, addrs: &[SocketAddr]) -> ureq::Agent {
    // Pinned to pre-validated addresses: a relay would resolve the target itself.
    let config = lumen_common::net_proxy::direct(ureq::Agent::config_builder())
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .build(),
        )
        .http_status_as_error(false)
        .timeout_global(Some(limits.timeout))
        .timeout_connect(Some(limits.connect_timeout))
        .max_redirects(0)
        .build();
    ureq::Agent::with_parts(
        config,
        DefaultConnector::default(),
        PinnedResolver {
            addrs: addrs.to_vec(),
        },
    )
}

/// [`fetch_readable_text`] with explicit limits (tests and callers with tighter budgets).
pub fn fetch_with_limits(url: &str, limits: FetchLimits) -> Result<String, String> {
    let mut current = url.trim().to_string();
    for hop in 0..=limits.max_redirects {
        let validated = validate_url_with(&current, &|host, port| {
            use std::net::ToSocketAddrs;
            (host, port)
                .to_socket_addrs()
                .map(|addrs| addrs.collect())
                .map_err(|err| format!("could not resolve host '{host}': {err}"))
        })?;
        let checked = validated.normalized;
        let client = pinned_client(limits, &validated.addrs);
        let mut resp = client
            .get(&checked)
            .header("User-Agent", "lumen-fetch/1.0")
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
        if !readable_content_type(&content_type) {
            let mime = content_type.split(';').next().unwrap_or("").trim();
            return Err(format!(
                "unsupported content type '{mime}': only readable text types are fetched"
            ));
        }
        let mut bytes = Vec::new();
        resp.body_mut()
            .as_reader()
            .take(limits.max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|err| format!("failed to read response body: {err}"))?;
        if bytes.len() as u64 > limits.max_bytes {
            bytes.truncate(limits.max_bytes as usize);
        }
        let body = String::from_utf8_lossy(&bytes);
        let text = if is_html_type(&content_type) {
            extract_readable(&body).1
        } else {
            body.trim().to_string()
        };
        return Ok(truncate_chars(&text, limits.max_chars));
    }
    Err("too many redirects".to_string())
}

/// One response of [`fetch_once_pinned`].
#[derive(Debug)]
pub struct PinnedResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The body was cut at the byte cap.
    pub truncated: bool,
}

/// Send one request to addresses the caller already vetted with the outbound policy, never
/// following a redirect (the caller checks each hop). The connection goes to `addrs` only.
pub fn fetch_once_pinned(
    method: &str,
    url: &str,
    addrs: &[SocketAddr],
    headers: &[(String, String)],
    body: Option<Vec<u8>>,
    timeout: Duration,
    max_bytes: u64,
) -> Result<PinnedResponse, String> {
    let limits = FetchLimits {
        timeout,
        ..FetchLimits::default()
    };
    let client = pinned_client(limits, addrs);
    let mut request = ureq::http::Request::builder().method(method).uri(url);
    request = request.header("User-Agent", "lumen-plugin/1.0");
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let request = request
        .body(body.unwrap_or_default())
        .map_err(|err| format!("bad request: {err}"))?;
    let mut response = client
        .run(request)
        .map_err(|err| format!("request failed: {err}"))?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
        })
        .collect();
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|err| format!("failed to read response body: {err}"))?;
    let truncated = bytes.len() as u64 > max_bytes;
    if truncated {
        bytes.truncate(max_bytes as usize);
    }
    Ok(PinnedResponse {
        status,
        headers,
        body: bytes,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_fetch_refuses_loopback_and_private_targets() {
        for url in [
            "http://127.0.0.1:9/",
            "http://localhost/",
            "http://169.254.169.254/latest/meta-data/",
            "file:///etc/passwd",
        ] {
            let err = fetch_readable_text(url).unwrap_err();
            assert!(
                err.contains("refused") || err.contains("unsupported scheme"),
                "{url}: {err}"
            );
        }
    }

    #[test]
    fn pinned_fetch_talks_to_the_given_address_and_does_not_follow_redirects() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            for reply in [
                "HTTP/1.1 302 Found\r\nLocation: http://elsewhere.invalid/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\nhello world",
            ] {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).expect("read");
                let seen = String::from_utf8_lossy(&buf[..n]).to_string();
                assert!(
                    seen.starts_with("GET /a HTTP/1.1") || seen.starts_with("POST /a HTTP/1.1"),
                    "{seen}"
                );
                assert!(seen.to_lowercase().contains("x-probe: 1"), "{seen}");
                stream.write_all(reply.as_bytes()).expect("write");
            }
        });
        let url = "http://names.invalid/a";
        let headers = vec![("X-Probe".to_owned(), "1".to_owned())];
        let first = fetch_once_pinned(
            "GET",
            url,
            &[addr],
            &headers,
            None,
            Duration::from_secs(5),
            1024,
        )
        .expect("first");
        assert_eq!(first.status, 302);
        assert!(
            first
                .headers
                .iter()
                .any(|(k, v)| k == "location" && v.contains("elsewhere.invalid"))
        );
        let second = fetch_once_pinned(
            "POST",
            url,
            &[addr],
            &headers,
            Some(b"x".to_vec()),
            Duration::from_secs(5),
            5,
        )
        .expect("second");
        assert_eq!(
            (second.status, second.body.as_slice(), second.truncated),
            (200, &b"hello"[..], true)
        );
        server.join().expect("server");
    }
}
