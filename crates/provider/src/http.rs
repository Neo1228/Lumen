//! HTTP plumbing shared by the OpenAI-compatible, native and Ollama adapters.

use std::io::Read;
use std::time::Duration;

use serde_json::Value;
use ureq::config::ConfigBuilder;
use ureq::typestate::{AgentScope, WithBody};

use crate::types::ProviderError;
use crate::wire::extract_api_error;

/// Longest `Retry-After` honoured; a longer hint is clamped, not trusted blindly.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);

/// TCP connect budget for every provider HTTP agent.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Total body budget for non-streaming JSON requests.
pub(crate) const BODY_RECV_TIMEOUT: Duration = Duration::from_secs(300);

/// Per-transport-read budget for streamed answers: a gateway that goes quiet for this long is a dead
/// connection, not a slow model. Token streams normally read every few milliseconds.
pub(crate) const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(120);

/// Agent for streaming responses. `timeout_per_read` is an *idle* timeout (ureq restarts it for every
/// transport read), so a live model can stream for as long as it needs while a half-open socket is
/// dropped after [`STREAM_IDLE_TIMEOUT`]. `timeout_recv_body` is cleared: it is a total body budget
/// and would cut off a long answer at an arbitrary point.
pub(crate) fn streaming_agent() -> ureq::Agent {
    new_agent(|config| {
        config
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_per_read(Some(STREAM_IDLE_TIMEOUT))
            .timeout_recv_body(None)
    })
}

/// A ureq agent with native TLS that reports HTTP error statuses as responses, not errors.
pub(crate) fn new_agent(
    configure: impl FnOnce(ConfigBuilder<AgentScope>) -> ConfigBuilder<AgentScope>,
) -> ureq::Agent {
    let builder = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .build(),
        )
        .http_status_as_error(false);
    ureq::Agent::new_with_config(configure(builder).build())
}

/// `Retry-After` in whole seconds (the HTTP-date form is not honoured), clamped.
pub(crate) fn parse_retry_after(value: &str) -> Option<Duration> {
    let seconds = value.trim().parse::<u64>().ok()?;
    Some(Duration::from_secs(seconds).min(MAX_RETRY_AFTER))
}

/// Typed error for a non-2xx response: status, readable message and the `Retry-After` hint.
pub(crate) fn status_error(
    resp: &mut ureq::http::Response<ureq::Body>,
    status: u16,
) -> ProviderError {
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(parse_retry_after);
    let body = read_error_body(resp);
    ProviderError::Status {
        status,
        message: extract_api_error(&body),
        retry_after,
    }
}

/// Most of an error body that is read; a hostile or broken server cannot make us buffer more.
pub(crate) const MAX_ERROR_BODY_BYTES: u64 = 64 * 1024;

/// At most [`MAX_ERROR_BODY_BYTES`] of the body as lossy UTF-8; read failures end the text.
fn read_error_body(resp: &mut ureq::http::Response<ureq::Body>) -> String {
    read_capped(resp.body_mut().as_reader())
}

/// `reader` up to [`MAX_ERROR_BODY_BYTES`] as lossy UTF-8; an I/O error ends the text there.
pub(crate) fn read_capped(reader: impl Read) -> String {
    let mut bytes = Vec::new();
    let _ = reader.take(MAX_ERROR_BODY_BYTES).read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Read a response body as UTF-8, refusing more than `max` bytes instead of buffering without bound.
pub(crate) fn read_body_text(
    resp: &mut ureq::http::Response<ureq::Body>,
    max: u64,
) -> Result<String, ProviderError> {
    read_text_capped(resp.body_mut().as_reader(), max)
}

fn read_text_capped(reader: impl Read, max: u64) -> Result<String, ProviderError> {
    let mut bytes = Vec::new();
    reader
        .take(max.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|err| ProviderError::ReadBody(Box::new(ureq::Error::Io(err))))?;
    if bytes.len() as u64 > max {
        return Err(ProviderError::Parse(format!(
            "response exceeds {max} bytes"
        )));
    }
    String::from_utf8(bytes)
        .map_err(|err| ProviderError::Parse(format!("response is not valid UTF-8: {err}")))
}

pub(crate) fn is_success(status: u16) -> bool {
    (200..300).contains(&status)
}

/// POST `body` as JSON; transport failures become [`ProviderError::Request`].
pub(crate) fn send_json(
    builder: ureq::RequestBuilder<WithBody>,
    body: &Value,
) -> Result<ureq::http::Response<ureq::Body>, ProviderError> {
    builder
        .send_json(body)
        .map_err(|err| ProviderError::Request(Box::new(err)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_text_is_refused_past_its_cap() {
        assert_eq!(
            read_text_capped(&b"hello"[..], 5).ok().as_deref(),
            Some("hello")
        );
        let err = read_text_capped(&b"hello!"[..], 5)
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert!(err.contains("exceeds 5 bytes"), "{err}");
        assert!(read_text_capped(&[0xffu8][..], 5).is_err());
    }
}
