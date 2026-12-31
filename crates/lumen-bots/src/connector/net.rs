//! HTTP plumbing shared by the connectors: a bounded JSON client, error classification that
//! never leaks a token, and endpoint checks.

use lumen_common::percent::encode;
use lumen_common::url_policy::{authority_host, is_loopback_host};
use lumen_common::web_policy::PinnedResolver;
use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;

use serde_json::Value;
use ureq::config::ConfigBuilder;
use ureq::typestate::AgentScope;
use ureq::unversioned::transport::DefaultConnector;

/// Largest response body a connector reads.
const BODY_CAP: u64 = 4 * 1024 * 1024;
/// Largest media file a connector downloads (Telegram's Bot API download cap).
pub(crate) const MAX_MEDIA_BYTES: u64 = 20 * 1024 * 1024;
/// Longest a rate-limit wait is honoured before the call gives up.
pub(crate) const MAX_RETRY_WAIT: Duration = Duration::from_secs(30);

/// How a failed call should be treated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The token was rejected; retrying cannot help.
    Auth,
    /// The service asked us to wait.
    RateLimited(Duration),
    /// Another client already polls this bot (Telegram 409).
    Conflict,
    /// Network or server trouble; retry with backoff.
    Transient,
    /// Anything else the service refused.
    Rejected,
}

/// A failed connector call. The message never contains a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorError {
    pub kind: ErrorKind,
    pub message: String,
}

impl ConnectorError {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub(crate) fn transient(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Transient, message)
    }
}

impl fmt::Display for ConnectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConnectorError {}

/// `text` with every non-empty secret replaced by `***`.
pub(crate) fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_owned();
    for secret in secrets.iter().filter(|s| s.len() >= 4) {
        out = out.replace(secret, "***");
    }
    out
}

fn scheme_and_host(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    // A URL that carries credentials is refused, not stripped.
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    Some((scheme, authority_host(url)?))
}

fn host_matches(host: &str, suffixes: &[&str]) -> bool {
    suffixes
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

/// Check an API base configured by the owner: `https` anywhere, or plain `http` on loopback.
///
/// # Errors
/// Describes why the URL is not allowed.
pub fn validate_endpoint(url: &str) -> Result<(), String> {
    match scheme_and_host(url) {
        Some(("https", _)) => Ok(()),
        Some(("http", host)) if is_loopback_host(host) => Ok(()),
        _ => Err("an endpoint must be https, or http on this computer".to_owned()),
    }
}

/// Check a websocket URL a service handed back: `wss` on one of `suffixes`, or `ws`/`wss` on
/// loopback (hermetic fakes). A compromised answer cannot steer the socket to another host.
///
/// # Errors
/// Describes why the URL is not allowed.
pub fn validate_socket_url(url: &str, suffixes: &[&str]) -> Result<(), String> {
    match scheme_and_host(url) {
        Some(("wss", host)) if host_matches(host, suffixes) || is_loopback_host(host) => Ok(()),
        Some(("ws", host)) if is_loopback_host(host) => Ok(()),
        _ => Err("the service returned a websocket address outside its own domain".to_owned()),
    }
}

/// A JSON HTTP client with a total timeout.
#[derive(Clone, Debug)]
pub(crate) struct Http {
    agent: ureq::Agent,
}

/// A decoded response.
#[derive(Debug)]
pub(crate) struct Reply {
    pub status: u16,
    pub json: Value,
    pub retry_after: Option<Duration>,
    pub www_authenticate: Option<String>,
    /// Where a redirect that was not followed points.
    pub location: Option<String>,
}

fn config(timeout: Duration) -> ConfigBuilder<AgentScope> {
    lumen_common::net_proxy::apply(ureq::Agent::config_builder())
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .build(),
        )
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .timeout_connect(Some(Duration::from_secs(10)))
}

/// Whether a proxy carries requests to `uri`, and so finds its address itself.
pub(crate) fn is_proxied(uri: &ureq::http::Uri) -> bool {
    config(Duration::ZERO)
        .build()
        .proxy()
        .is_some_and(|proxy| !proxy.is_no_proxy(uri))
}

impl Http {
    pub(crate) fn new(timeout: Duration) -> Self {
        Self {
            agent: ureq::Agent::new_with_config(config(timeout).build()),
        }
    }

    /// A client for `uri` alone that follows no redirect and connects only to `addrs`, unless a
    /// proxy carries the request.
    pub(crate) fn pinned(timeout: Duration, uri: &ureq::http::Uri, addrs: Vec<SocketAddr>) -> Self {
        let config = config(timeout).max_redirects(0).build();
        let agent = if is_proxied(uri) {
            ureq::Agent::new_with_config(config)
        } else {
            let resolver = PinnedResolver { addrs };
            ureq::Agent::with_parts(config, DefaultConnector::default(), resolver)
        };
        Self { agent }
    }

    fn finish(
        mut response: ureq::http::Response<ureq::Body>,
        secrets: &[&str],
    ) -> Result<Reply, ConnectorError> {
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|text| text.trim().parse::<f64>().ok())
            .map(|secs| Duration::from_secs_f64(secs.clamp(0.0, 3600.0)));
        let www_authenticate = response
            .headers()
            .get("www-authenticate")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let text = response
            .body_mut()
            .with_config()
            .limit(BODY_CAP)
            .read_to_string()
            .map_err(|err| {
                ConnectorError::transient(redact(
                    &format!("cannot read the response: {err}"),
                    secrets,
                ))
            })?;
        let json = if text.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::Null)
        };
        Ok(Reply {
            status,
            json,
            retry_after,
            www_authenticate,
            location,
        })
    }

    fn failed(err: &ureq::Error, secrets: &[&str]) -> ConnectorError {
        ConnectorError::transient(redact(&format!("request failed: {err}"), secrets))
    }

    pub(crate) fn get(
        &self,
        url: &str,
        headers: &[(&str, String)],
        secrets: &[&str],
    ) -> Result<Reply, ConnectorError> {
        let mut request = self.agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, value.as_str());
        }
        let response = request.call().map_err(|err| Self::failed(&err, secrets))?;
        Self::finish(response, secrets)
    }

    pub(crate) fn post_json(
        &self,
        url: &str,
        headers: &[(&str, String)],
        body: &Value,
        secrets: &[&str],
    ) -> Result<Reply, ConnectorError> {
        let mut request = self.agent.post(url);
        for (name, value) in headers {
            request = request.header(*name, value.as_str());
        }
        let response = request
            .send_json(body)
            .map_err(|err| Self::failed(&err, secrets))?;
        Self::finish(response, secrets)
    }

    pub(crate) fn get_bytes(
        &self,
        url: &str,
        headers: &[(&str, String)],
        secrets: &[&str],
    ) -> Result<(u16, Vec<u8>), ConnectorError> {
        let mut request = self.agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, value.as_str());
        }
        let mut response = request.call().map_err(|err| Self::failed(&err, secrets))?;
        let status = response.status().as_u16();
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_MEDIA_BYTES)
            .read_to_vec()
            .map_err(|err| {
                ConnectorError::transient(redact(
                    &format!("cannot read the response: {err}"),
                    secrets,
                ))
            })?;
        Ok((status, bytes))
    }

    pub(crate) fn post_form(
        &self,
        url: &str,
        headers: &[(&str, String)],
        pairs: &[(&str, &str)],
        secrets: &[&str],
    ) -> Result<Reply, ConnectorError> {
        let body = pairs
            .iter()
            .map(|(key, value)| format!("{}={}", encode(key, b""), encode(value, b"")))
            .collect::<Vec<_>>()
            .join("&");
        let mut request = self.agent.post(url);
        for (name, value) in headers {
            request = request.header(*name, value.as_str());
        }
        let response = request
            .content_type("application/x-www-form-urlencoded")
            .send(body.as_str())
            .map_err(|err| Self::failed(&err, secrets))?;
        Self::finish(response, secrets)
    }

    pub(crate) fn post_empty(
        &self,
        url: &str,
        headers: &[(&str, String)],
        secrets: &[&str],
    ) -> Result<Reply, ConnectorError> {
        let mut request = self.agent.post(url);
        for (name, value) in headers {
            request = request.header(*name, value.as_str());
        }
        let response = request
            .content_type("application/x-www-form-urlencoded")
            .send_empty()
            .map_err(|err| Self::failed(&err, secrets))?;
        Self::finish(response, secrets)
    }
}

/// Retry `call` once after a rate-limit answer when the wait is short.
pub(crate) fn with_rate_limit_retry<T>(
    mut call: impl FnMut() -> Result<T, ConnectorError>,
) -> Result<T, ConnectorError> {
    match call() {
        Err(ConnectorError {
            kind: ErrorKind::RateLimited(wait),
            ..
        }) if wait <= MAX_RETRY_WAIT => {
            std::thread::sleep(wait);
            call()
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redaction_removes_every_copy_of_a_secret() {
        let text = "GET https://api.telegram.org/bot123:ABCDEF/getMe failed: 123:ABCDEF";
        assert_eq!(
            redact(text, &["123:ABCDEF"]),
            "GET https://api.telegram.org/bot***/getMe failed: ***"
        );
        assert_eq!(redact("abc", &["ab"]), "abc", "short secrets are ignored");
    }

    #[test]
    fn endpoints_must_be_https_or_loopback_http() {
        assert!(validate_endpoint("https://gateway.bots.invalid").is_ok());
        assert!(validate_endpoint("http://127.0.0.1:8080").is_ok());
        assert!(validate_endpoint("http://localhost:9").is_ok());
        assert!(validate_endpoint("http://[::1]:9").is_ok());
        assert!(validate_endpoint("http://gateway.bots.invalid").is_err());
        assert!(validate_endpoint("https://user:pw@host").is_err());
        assert!(validate_endpoint("ftp://x").is_err());
    }

    #[test]
    fn socket_urls_stay_on_the_services_domain() {
        let slack = ["slack.com"];
        assert!(validate_socket_url("wss://wss-primary.slack.com/link/?ticket=1", &slack).is_ok());
        assert!(validate_socket_url("wss://slack.com/x", &slack).is_ok());
        assert!(validate_socket_url("wss://evilslack.com/x", &slack).is_err());
        assert!(validate_socket_url("wss://slack.com.evil.net/x", &slack).is_err());
        assert!(validate_socket_url("ws://wss.slack.com/x", &slack).is_err());
        assert!(validate_socket_url("ws://127.0.0.1:4000/x", &slack).is_ok());
    }

    #[test]
    fn a_short_rate_limit_is_retried_once() {
        let mut calls = 0;
        let result = with_rate_limit_retry(|| {
            calls += 1;
            if calls == 1 {
                Err(ConnectorError::new(
                    ErrorKind::RateLimited(Duration::from_millis(5)),
                    "slow down",
                ))
            } else {
                Ok(calls)
            }
        });
        assert_eq!(result, Ok(2));
        let long = with_rate_limit_retry::<()>(|| {
            Err(ConnectorError::new(
                ErrorKind::RateLimited(Duration::from_secs(600)),
                "later",
            ))
        });
        assert!(long.is_err());
    }
}
