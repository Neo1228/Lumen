//! Generic REST plumbing for the account-based clients: any method, response headers kept, rate-limit
//! headers parsed and failures classified. Credentials only travel to `https://` (or loopback) hosts.

use std::time::Duration;

use serde_json::Value;

use crate::error::IntegrationsError;

/// Timeout for one provider request.
const TIMEOUT: Duration = Duration::from_secs(20);
/// Epoch values above this are milliseconds.
const MILLIS_THRESHOLD: u64 = 100_000_000_000;

/// A finished HTTP exchange (any status).
#[derive(Clone, Debug, Default)]
pub struct Reply {
    /// HTTP status code.
    pub status: u16,
    /// Response headers with lower-cased names.
    pub headers: Vec<(String, String)>,
    /// Body text, capped at 1 MiB.
    pub body: String,
}

impl Reply {
    /// First header named `name` (case-insensitive).
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    }

    /// Whether the status is 2xx.
    #[must_use]
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Body parsed as JSON.
    ///
    /// # Errors
    /// The body is not JSON.
    pub fn json(&self) -> Result<Value, IntegrationsError> {
        serde_json::from_str(&self.body)
            .map_err(|err| IntegrationsError::Json(format!("invalid JSON response: {err}")))
    }

    /// Rate-limit state the response reported, if any header was present.
    #[must_use]
    pub fn rate_limit(&self) -> Option<RateLimit> {
        RateLimit::from_headers(&self.headers)
    }
}

/// One request. Build with [`Call::new`] and add headers/body fluently.
#[derive(Clone, Debug)]
pub struct Call {
    method: &'static str,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

impl Call {
    /// A call with `method` (`GET`, `POST`, `PUT`, `PATCH`, `DELETE`) to `url`.
    #[must_use]
    pub fn new(method: &'static str, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: vec![("Accept".into(), "application/json".into())],
            body: None,
        }
    }

    /// Add a header.
    #[must_use]
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    /// Send `value` as the JSON body.
    #[must_use]
    pub fn json(self, value: &Value) -> Self {
        self.json_as("application/json", value)
    }

    /// Send `value` as JSON with an explicit media type (JSON Patch, for example).
    #[must_use]
    pub fn json_as(mut self, content_type: &str, value: &Value) -> Self {
        self.headers
            .push(("Content-Type".into(), content_type.into()));
        self.body = Some(value.to_string());
        self
    }

    /// Send `body` as an `application/x-www-form-urlencoded` body.
    #[must_use]
    pub fn form(mut self, pairs: &[(&str, &str)]) -> Self {
        self.headers.push((
            "Content-Type".into(),
            "application/x-www-form-urlencoded".into(),
        ));
        self.body = Some(
            pairs
                .iter()
                .map(|(key, value)| {
                    format!(
                        "{}={}",
                        crate::codec::percent_encode(key),
                        crate::codec::percent_encode(value)
                    )
                })
                .collect::<Vec<_>>()
                .join("&"),
        );
        self
    }

    /// Run the call.
    ///
    /// # Errors
    /// The URL is not allowed to carry credentials, or the transport failed.
    pub fn send(self) -> Result<Reply, IntegrationsError> {
        if let Some(problem) = lumen_common::url_policy::transport_problem(&self.url, "URL")
            && !(lumen_common::url_policy::insecure_allowed() && self.url.starts_with("http://"))
        {
            return Err(IntegrationsError::Config(problem));
        }
        let agent = crate::http::agent(TIMEOUT, TIMEOUT);
        let mut builder = ureq::http::Request::builder()
            .method(self.method)
            .uri(&self.url);
        for (name, value) in &self.headers {
            builder = builder.header(name, value);
        }
        builder = builder.header("User-Agent", "lumen-integrations/1.0");
        let request = builder
            .body(self.body.unwrap_or_default())
            .map_err(|err| IntegrationsError::Http(format!("bad request: {err}")))?;
        let mut response = agent
            .run(request)
            .map_err(|err| IntegrationsError::Http(format!("request failed: {err}")))?;
        let headers = response
            .headers()
            .iter()
            .filter_map(|(name, value)| {
                value
                    .to_str()
                    .ok()
                    .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
            })
            .collect();
        let status = response.status().as_u16();
        let body = crate::http::read_text(&mut response).map_err(|err| {
            IntegrationsError::Http(format!("failed to read response body: {err}"))
        })?;
        Ok(Reply {
            status,
            headers,
            body,
        })
    }
}

/// Rate-limit figures from response headers (GitHub, GitLab, Linear and generic `Retry-After`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RateLimit {
    /// Requests allowed per window.
    pub limit: Option<u64>,
    /// Requests left in the window.
    pub remaining: Option<u64>,
    /// Unix time (seconds) the window resets.
    pub reset_at: Option<u64>,
    /// Seconds to wait before retrying (`Retry-After`).
    pub retry_after: Option<u64>,
    /// Bucket name (`core`, `graphql`, ...) when the host reports one.
    pub resource: String,
}

impl RateLimit {
    /// Parse the headers; `None` when no rate-limit header is present.
    #[must_use]
    pub fn from_headers(headers: &[(String, String)]) -> Option<Self> {
        let find = |names: &[&str]| -> Option<&str> {
            names.iter().find_map(|name| {
                headers
                    .iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value.as_str())
            })
        };
        let number = |names: &[&str]| find(names).and_then(|v| v.trim().parse::<u64>().ok());
        let limit = number(&[
            "x-ratelimit-limit",
            "ratelimit-limit",
            "x-ratelimit-requests-limit",
        ]);
        let remaining = number(&[
            "x-ratelimit-remaining",
            "ratelimit-remaining",
            "x-ratelimit-requests-remaining",
        ]);
        let reset_at = number(&[
            "x-ratelimit-reset",
            "ratelimit-reset",
            "x-ratelimit-requests-reset",
        ])
        .map(|value| {
            if value > MILLIS_THRESHOLD {
                value / 1000
            } else {
                value
            }
        });
        let retry_after = number(&["retry-after"]);
        let resource = find(&["x-ratelimit-resource"])
            .unwrap_or_default()
            .to_owned();
        if limit.is_none() && remaining.is_none() && reset_at.is_none() && retry_after.is_none() {
            return None;
        }
        Some(Self {
            limit,
            remaining,
            reset_at,
            retry_after,
            resource,
        })
    }

    /// One-line display such as `4990/5000 left (core), resets in 12 min`.
    #[must_use]
    pub fn summary(&self, now: u64) -> String {
        let mut text = match (self.remaining, self.limit) {
            (Some(left), Some(limit)) => format!("{left}/{limit} left"),
            (Some(left), None) => format!("{left} left"),
            _ => String::new(),
        };
        if !self.resource.is_empty() {
            text.push_str(&format!(" ({})", self.resource));
        }
        let wait = self
            .retry_after
            .or_else(|| self.reset_at.map(|at| at.saturating_sub(now)));
        if let Some(seconds) = wait {
            if !text.is_empty() {
                text.push_str(", ");
            }
            if seconds >= 120 {
                text.push_str(&format!("resets in {} min", seconds.div_ceil(60)));
            } else {
                text.push_str(&format!("resets in {seconds} s"));
            }
        }
        text
    }
}

/// What went wrong with a provider call, for stable user-facing copy.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FailureKind {
    /// 401: the token is wrong, expired or revoked.
    AuthExpired,
    /// 403 without a rate limit: the token lacks a scope or the account lacks access.
    ScopeMissing,
    /// 429, or 403 with no requests left.
    RateLimited {
        /// Seconds to wait, when the host said.
        retry_after: Option<u64>,
    },
    /// 404.
    NotFound,
    /// 5xx.
    Server,
    /// Anything else non-2xx.
    Other,
}

/// Classify a non-2xx reply.
#[must_use]
pub fn classify(reply: &Reply, now: u64) -> FailureKind {
    let limit = reply.rate_limit();
    let exhausted = limit.as_ref().is_some_and(|l| l.remaining == Some(0));
    let retry_after = limit.as_ref().and_then(|l| {
        l.retry_after
            .or_else(|| l.reset_at.map(|at| at.saturating_sub(now)))
    });
    match reply.status {
        401 => FailureKind::AuthExpired,
        429 => FailureKind::RateLimited { retry_after },
        403 if exhausted => FailureKind::RateLimited { retry_after },
        403 => FailureKind::ScopeMissing,
        404 => FailureKind::NotFound,
        500..=599 => FailureKind::Server,
        _ => FailureKind::Other,
    }
}

impl FailureKind {
    /// Copy for a failure of `provider`'s API, with `detail` (the host's message) appended.
    #[must_use]
    pub fn message(&self, provider: &str, detail: &str) -> String {
        let head = match self {
            Self::AuthExpired => {
                format!("{provider} rejected the token (expired or revoked); reconnect the account")
            }
            Self::ScopeMissing => format!(
                "{provider} denied access; the token may be missing a scope or the account lacks permission"
            ),
            Self::RateLimited {
                retry_after: Some(s),
            } => format!("{provider} rate limit reached; retry in {s} s"),
            Self::RateLimited { retry_after: None } => {
                format!("{provider} rate limit reached; retry later")
            }
            Self::NotFound => format!("{provider} could not find that resource"),
            Self::Server => format!("{provider} is having problems (server error)"),
            Self::Other => format!("{provider} request failed"),
        };
        let detail = detail.trim();
        if detail.is_empty() {
            head
        } else {
            let detail = lumen_core::textutil::truncate_with(detail, 200, "…");
            format!("{head}: {detail}")
        }
    }
}

/// Turn a non-2xx reply into an error carrying classified copy.
#[must_use]
pub fn failure(provider: &str, reply: &Reply, now: u64) -> IntegrationsError {
    IntegrationsError::Http(classify(reply, now).message(provider, &error_detail(&reply.body)))
}

/// The most useful short message of a JSON error body (`message`, `error`, `errorMessages`, ...).
#[must_use]
pub fn error_detail(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return body.trim().chars().take(200).collect();
    };
    let pick = |value: &Value| -> Option<String> {
        value.as_str().map(str::to_owned).or_else(|| {
            value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
    };
    for key in ["message", "error_description", "error", "errorMessage"] {
        if let Some(text) = value.get(key).and_then(pick)
            && !text.trim().is_empty()
        {
            return text;
        }
    }
    if let Some(list) = value.get("errorMessages").and_then(Value::as_array) {
        let joined: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
        if !joined.is_empty() {
            return joined.join("; ");
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn github_headers_parse_with_resource() {
        let limit = RateLimit::from_headers(&headers(&[
            ("x-ratelimit-limit", "5000"),
            ("x-ratelimit-remaining", "4999"),
            ("x-ratelimit-reset", "1700000600"),
            ("x-ratelimit-resource", "core"),
        ]))
        .unwrap();
        assert_eq!(limit.limit, Some(5000));
        assert_eq!(
            limit.summary(1_700_000_000),
            "4999/5000 left (core), resets in 10 min"
        );
    }

    #[test]
    fn linear_millisecond_reset_is_normalised() {
        let limit = RateLimit::from_headers(&headers(&[
            ("x-ratelimit-requests-limit", "1500"),
            ("x-ratelimit-requests-remaining", "0"),
            ("x-ratelimit-requests-reset", "1700000030000"),
        ]))
        .unwrap();
        assert_eq!(limit.reset_at, Some(1_700_000_030));
        assert_eq!(limit.summary(1_700_000_000), "0/1500 left, resets in 30 s");
    }

    #[test]
    fn no_headers_means_no_rate_limit() {
        assert_eq!(
            RateLimit::from_headers(&headers(&[("content-type", "x")])),
            None
        );
    }

    fn reply(status: u16, pairs: &[(&str, &str)], body: &str) -> Reply {
        Reply {
            status,
            headers: headers(pairs),
            body: body.into(),
        }
    }

    #[test]
    fn classification_separates_auth_scope_rate_and_missing() {
        let now = 1_700_000_000;
        assert_eq!(
            classify(&reply(401, &[], ""), now),
            FailureKind::AuthExpired
        );
        assert_eq!(
            classify(&reply(403, &[], ""), now),
            FailureKind::ScopeMissing
        );
        assert_eq!(classify(&reply(404, &[], ""), now), FailureKind::NotFound);
        assert_eq!(classify(&reply(502, &[], ""), now), FailureKind::Server);
        assert_eq!(
            classify(&reply(429, &[("retry-after", "42")], ""), now),
            FailureKind::RateLimited {
                retry_after: Some(42)
            }
        );
        assert_eq!(
            classify(
                &reply(
                    403,
                    &[
                        ("x-ratelimit-remaining", "0"),
                        ("x-ratelimit-reset", "1700000090")
                    ],
                    ""
                ),
                now
            ),
            FailureKind::RateLimited {
                retry_after: Some(90)
            }
        );
    }

    #[test]
    fn failure_copy_includes_the_hosts_message() {
        let err = failure(
            "Gitea",
            &reply(401, &[], r#"{"message":"token is invalid"}"#),
            0,
        );
        assert_eq!(
            err.to_string(),
            "Gitea rejected the token (expired or revoked); reconnect the account: token is invalid"
        );
    }

    #[test]
    fn credentials_never_go_to_plain_http_on_other_hosts() {
        let err = Call::new("GET", "http://198.51.100.7/api")
            .send()
            .unwrap_err();
        assert!(err.to_string().contains("plain http://"), "{err}");
    }

    #[test]
    fn error_detail_reads_common_shapes() {
        assert_eq!(error_detail(r#"{"message":"nope"}"#), "nope");
        assert_eq!(error_detail(r#"{"error":{"message":"deep"}}"#), "deep");
        assert_eq!(error_detail(r#"{"errorMessages":["a","b"]}"#), "a; b");
        assert_eq!(error_detail("plain text"), "plain text");
    }
}
