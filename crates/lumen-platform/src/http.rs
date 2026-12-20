//! Outbound HTTP for the platform services: update manifests and payloads, and the optional
//! telemetry and crash endpoints.
//!
//! Policy: `https` only, except that loopback hosts may use plain `http` (a local fake in tests,
//! a self-hosted collector on the same machine). Redirects are followed by hand, at most
//! [`MAX_HOPS`] times, and every hop must pass the same scheme rule; a hop to a non-loopback
//! host must also pass the shared SSRF check (`lumen_common::web_policy`), so a release URL
//! cannot be bounced to a private address.

use std::io::Read;
use std::net::IpAddr;
use std::time::Duration;

use lumen_common::web_policy;

use crate::error::{PlatformError, Result};

/// Redirect hops followed before giving up.
pub const MAX_HOPS: usize = 5;
/// Upper bound for a text body (manifest, release list, checksums): 4 MiB.
pub const TEXT_CAP: u64 = 4 * 1024 * 1024;

/// An endpoint URL that passed [`check_endpoint`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub scheme: String,
    pub host: String,
    pub loopback: bool,
}

/// True for `localhost` and loopback IP literals.
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare.eq_ignore_ascii_case("localhost")
        || bare.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Validate a URL for an outbound request: `https`, or `http` to a loopback host; no embedded
/// credentials, whitespace or control characters.
pub fn check_endpoint(url: &str) -> Result<Endpoint> {
    let trimmed = url.trim();
    if trimmed
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(PlatformError::Config(
            "URL contains whitespace or control characters".to_owned(),
        ));
    }
    let (scheme, rest) = trimmed
        .split_once("://")
        .ok_or_else(|| PlatformError::Config("URL must start with https://".to_owned()))?;
    let scheme = scheme.to_ascii_lowercase();
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err(PlatformError::Config(
            "URL must not embed credentials".to_owned(),
        ));
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or("").to_owned(),
        None => authority.split(':').next().unwrap_or("").to_owned(),
    };
    if host.is_empty() {
        return Err(PlatformError::Config("URL has no host".to_owned()));
    }
    let loopback = is_loopback_host(&host);
    match scheme.as_str() {
        "https" => {}
        "http" if loopback => {}
        _ => {
            return Err(PlatformError::Config(
                "URL must use https:// (http:// is allowed only for localhost)".to_owned(),
            ));
        }
    }
    Ok(Endpoint {
        scheme,
        host,
        loopback,
    })
}

/// Build the shared agent: no automatic redirects, status codes are not errors.
fn agent(global: Duration) -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .build(),
            )
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_global(Some(global))
            .timeout_connect(Some(Duration::from_secs(10)))
            .user_agent(concat!("Lumen/", env!("CARGO_PKG_VERSION")))
            .build(),
    )
}

/// A response whose body has not been read yet.
pub struct Reply {
    pub status: u16,
    /// Final URL after redirects.
    pub url: String,
    inner: ureq::http::Response<ureq::Body>,
}

impl Reply {
    /// A response header, case-insensitive.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.inner
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    /// Declared `Content-Length`, when present.
    #[must_use]
    pub fn content_length(&self) -> Option<u64> {
        self.header("content-length")
            .and_then(|value| value.trim().parse().ok())
    }

    /// Streaming reader over the body.
    pub fn reader(self) -> impl Read {
        self.inner.into_body().into_reader()
    }

    /// The body as text, capped at `cap` bytes.
    pub fn text(mut self, cap: u64) -> Result<String> {
        self.inner
            .body_mut()
            .with_config()
            .limit(cap)
            .read_to_string()
            .map_err(|err| PlatformError::Http(format!("could not read response: {err}")))
    }
}

/// `GET url` with extra headers, following redirects under the module policy.
pub fn get(url: &str, headers: &[(&str, &str)], timeout: Duration) -> Result<Reply> {
    check_endpoint(url)?;
    let agent = agent(timeout);
    let mut current = url.trim().to_owned();
    for hop in 0..=MAX_HOPS {
        let mut request = agent.get(&current);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = request
            .call()
            .map_err(|err| PlatformError::Http(format!("request failed: {err}")))?;
        let status = response.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_HOPS {
                return Err(PlatformError::Http("too many redirects".to_owned()));
            }
            let location = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| PlatformError::Http("redirect without a location".to_owned()))?;
            let next =
                web_policy::resolve_redirect(&current, location).map_err(PlatformError::Http)?;
            let endpoint = check_endpoint(&next)?;
            if !endpoint.loopback {
                web_policy::validate_url(&next).map_err(PlatformError::Http)?;
            }
            current = next;
            continue;
        }
        return Ok(Reply {
            status,
            url: current,
            inner: response,
        });
    }
    Err(PlatformError::Http("too many redirects".to_owned()))
}

/// `GET url` as text (200 only), capped at [`TEXT_CAP`].
pub fn get_text(url: &str, headers: &[(&str, &str)], timeout: Duration) -> Result<String> {
    let reply = get(url, headers, timeout)?;
    if reply.status != 200 {
        return Err(PlatformError::Http(format!(
            "HTTP {} from {}",
            reply.status,
            redact_url(url)
        )));
    }
    reply.text(TEXT_CAP)
}

/// `POST` a JSON body; returns the status code. Redirects are not followed.
pub fn post_json(url: &str, body: &str, timeout: Duration) -> Result<u16> {
    check_endpoint(url)?;
    let response = agent(timeout)
        .post(url.trim())
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|err| PlatformError::Http(format!("request failed: {err}")))?;
    Ok(response.status().as_u16())
}

/// The URL without its query string, for messages and logs (query strings can carry tokens).
#[must_use]
pub fn redact_url(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or("").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_policy_allows_https_and_loopback_http_only() {
        assert!(check_endpoint("https://releases.invalid/latest.json").is_ok());
        assert!(check_endpoint("http://127.0.0.1:8080/x").is_ok());
        assert!(check_endpoint("http://localhost/x").is_ok());
        assert!(check_endpoint("http://[::1]:9/x").is_ok());
        for bad in [
            "http://releases.invalid/latest.json",
            "ftp://releases.invalid/x",
            "file:///etc/passwd",
            "https://user:pw@releases.invalid/x",
            "https://releases.invalid/a b",
            "https://",
            "",
        ] {
            assert!(check_endpoint(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn query_strings_are_dropped_from_messages() {
        assert_eq!(
            redact_url("https://h.invalid/a?token=abc#x"),
            "https://h.invalid/a"
        );
    }
}
