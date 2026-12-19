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
        ureq::Agent::config_builder()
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
    let config = ureq::Agent::config_builder()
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
}
