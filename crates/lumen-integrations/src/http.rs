//! Shared HTTP plumbing: one agent builder/runner for forge clients and update checks, plus one
//! request to addresses the caller already vetted.

use std::io::Read;
use std::net::SocketAddr;
use std::time::Duration;

use lumen_common::web_policy::{FetchLimits, PinnedResolver};

use crate::error::IntegrationsError;

/// Build an agent with the given global and connect timeouts.
pub(crate) fn agent(global: Duration, connect: Duration) -> ureq::Agent {
    lumen_common::net_tls::agent(
        lumen_common::net_proxy::apply(ureq::Agent::config_builder())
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

fn pinned_client(limits: FetchLimits, addrs: &[SocketAddr]) -> ureq::Agent {
    // Pinned to pre-validated addresses: a relay would resolve the target itself.
    let config = lumen_common::net_proxy::direct(ureq::Agent::config_builder())
        .http_status_as_error(false)
        .timeout_global(Some(limits.timeout))
        .timeout_connect(Some(limits.connect_timeout))
        .max_redirects(0)
        .build();
    lumen_common::net_tls::agent_with_resolver(
        config,
        PinnedResolver {
            addrs: addrs.to_vec(),
        },
    )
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
    fn both_agents_offer_tls_1_3() -> Result<(), String> {
        use lumen_common::testutil::tls_hello::{TLS13, capture_client_hello};
        let shared = capture_client_hello(|port| {
            let agent = agent(Duration::from_secs(10), Duration::from_secs(5));
            let _ = agent.get(format!("https://127.0.0.1:{port}/")).call();
        })?;
        let pinned = capture_client_hello(|port| {
            let addrs = [SocketAddr::from(([127, 0, 0, 1], port))];
            let client = pinned_client(FetchLimits::default(), &addrs);
            let _ = client.get(format!("https://pinned.invalid:{port}/")).call();
        })?;
        assert!(shared.offers(TLS13), "{shared:04x?}");
        assert!(pinned.offers(TLS13), "{pinned:04x?}");
        Ok(())
    }

    #[test]
    fn pinned_fetch_talks_to_the_given_address_and_does_not_follow_redirects() {
        use std::io::Write as _;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            for reply in [
                "HTTP/1.1 302 Found\r\nLocation: http://elsewhere.invalid/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\nhello world",
            ] {
                let (mut stream, _) = listener.accept().expect("accept");
                let request = lumen_common::testutil::read_http_request(&mut stream);
                let seen = String::from_utf8_lossy(&request).to_string();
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
