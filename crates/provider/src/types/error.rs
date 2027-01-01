use super::*;

/// Why a request failed, decided once by the code that saw the error.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FailureCause {
    /// A short rate-limit window; it lifts by itself.
    RateLimit,
    /// The plan's or account's allowance is spent.
    UsageLimit,
    /// Credentials were refused or are missing.
    Auth,
    /// The user or the host cancelled the request.
    Cancelled,
    /// The provider's server failed.
    Server,
    /// The server's certificate was not accepted; only a change of trust settings helps.
    Certificate,
    #[default]
    Other,
}

/// A failed request as hosts see it: the typed cause next to the text to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub cause: FailureCause,
    /// HTTP status, when the failure carried one.
    pub status: Option<u16>,
    pub message: String,
}

impl Failure {
    /// Classify a failure that arrives as text only (an agent CLI, a remote host, a transcript).
    /// A status is read only where the text names it as one, so digits in a request id or a crash
    /// report do not count; limit phrases count only when no other status contradicts them.
    #[must_use]
    pub fn from_text(message: impl Into<String>) -> Self {
        let message = message.into();
        let lower = message.to_ascii_lowercase();
        let status = stated_status(&lower);
        let cause = if lower == "cancelled" || lower == "request cancelled" {
            FailureCause::Cancelled
        } else if status == Some(402) || mentions_usage_limit(&lower) {
            FailureCause::UsageLimit
        } else {
            match status {
                Some(status) => cause_of_status(status),
                None if [
                    "rate limit",
                    "rate-limit",
                    "rate_limit",
                    "too many requests",
                ]
                .iter()
                .any(|phrase| lower.contains(phrase)) =>
                {
                    FailureCause::RateLimit
                }
                None => FailureCause::Other,
            }
        };
        Self {
            cause,
            status,
            message,
        }
    }
}

pub(super) fn mentions_usage_limit(lower: &str) -> bool {
    ["usage limit", "usage_limit", "insufficient_quota", "quota"]
        .iter()
        .any(|phrase| lower.contains(phrase))
}

/// The status a message states as `HTTP 429`, `status 429`, `status: 429` or `code: 429`.
pub(super) fn stated_status(lower: &str) -> Option<u16> {
    ["http ", "status ", "status: ", "code: "]
        .iter()
        .filter_map(|marker| {
            let at = lower.find(marker)? + marker.len();
            let digits: String = lower[at..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let status = digits.parse::<u16>().ok()?;
            (100..600).contains(&status).then_some((at, status))
        })
        .min_by_key(|(at, _)| *at)
        .map(|(_, status)| status)
}

pub(super) fn cause_of_status(status: u16) -> FailureCause {
    match status {
        401 | 403 => FailureCause::Auth,
        402 => FailureCause::UsageLimit,
        429 => FailureCause::RateLimit,
        500..=599 => FailureCause::Server,
        _ => FailureCause::Other,
    }
}

fn is_refusal(error: &ureq::Error) -> bool {
    matches!(error, ureq::Error::Io(io) if lumen_common::net_tls::is_refusal(io))
}

impl From<&ProviderError> for Failure {
    fn from(err: &ProviderError) -> Self {
        let message = err.to_string();
        let (cause, status) = match err {
            ProviderError::Cancelled => (FailureCause::Cancelled, None),
            ProviderError::MissingKey(_) => (FailureCause::Auth, None),
            ProviderError::Request(source) | ProviderError::ReadBody(source)
                if is_refusal(source) =>
            {
                (FailureCause::Certificate, None)
            }
            ProviderError::Status {
                status,
                message: body,
                ..
            } => {
                let spent = mentions_usage_limit(&body.to_ascii_lowercase());
                let cause = if spent {
                    FailureCause::UsageLimit
                } else {
                    cause_of_status(*status)
                };
                (cause, Some(*status))
            }
            ProviderError::Stream {
                status: Some(status),
                ..
            } => (cause_of_status(*status), Some(*status)),
            // Text the server or the harness reported: it may name the limit.
            ProviderError::Stream { .. } | ProviderError::Api(_) => {
                return Self::from_text(message);
            }
            // Everything else, a crash report included, is never read for limit phrases.
            _ => (FailureCause::Other, None),
        };
        Self {
            cause,
            status,
            message,
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::from_text(message)
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Self::from_text(message)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Why a provider call failed. Variants carry their source error (`Error::source`) and a typed
/// status where the retry policy needs one; `Display` keeps the wording users already see
/// (`HTTP error: …`, `API error: HTTP 429: …`), which hosts also parse for the status.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ProviderError {
    #[error("missing API key for {0}")]
    MissingKey(String),
    #[error("unknown or unavailable model {provider}/{model}: {reason}")]
    UnknownModel {
        provider: String,
        model: String,
        reason: String,
    },
    #[error("unsupported provider: {0}")]
    UnsupportedProvider(String),
    /// The request never produced a response (connect, TLS, timeout, ...).
    #[error("HTTP error: request failed: {0}")]
    Request(#[source] Box<ureq::Error>),
    /// The response arrived but its body could not be read.
    #[error("HTTP error: failed to read response body: {0}")]
    ReadBody(#[source] Box<ureq::Error>),
    /// The connection broke mid-stream.
    #[error("HTTP error: stream read failed: {0}")]
    StreamRead(#[source] std::io::Error),
    /// A failure a provider or harness reported as text (no status, never retried).
    #[error("API error: {0}")]
    Api(String),
    /// An error object inside an otherwise successful stream. `status` is the HTTP-style code
    /// the server put in it (`{"error":{"code":502,...}}`), when it did.
    #[error("API error: {message}")]
    Stream {
        message: String,
        status: Option<u16>,
    },
    /// A non-2xx HTTP response. `retry_after` is the server's `Retry-After` hint, if any.
    #[error("API error: HTTP {status}: {message}")]
    Status {
        status: u16,
        message: String,
        retry_after: Option<Duration>,
    },
    #[error("I/O error: {context}: {source}")]
    Io {
        context: &'static str,
        #[source]
        source: std::io::Error,
    },
    /// A response that is not valid JSON.
    #[error("parse error: invalid JSON response: {0}")]
    Json(#[source] serde_json::Error),
    /// A stream that is not valid UTF-8.
    #[error("parse error: invalid UTF-8 in SSE stream")]
    Utf8(#[source] std::str::Utf8Error),
    /// A malformed or over-limit payload.
    #[error("parse error: {0}")]
    Parse(String),
    /// An external agent cannot be held to planning (its name).
    #[error("{}", lumen_i18n::tr_args("permission.no_plan_mode", &[("agent", lumen_i18n::Arg::Str(.0))]))]
    NoPlanMode(String),
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

impl ProviderError {
    /// The server's `Retry-After` hint, when the failure carried one.
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Status { retry_after, .. } => *retry_after,
            _ => None,
        }
    }
}
