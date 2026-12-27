//! HTTP plumbing shared by the OpenAI-compatible, native and Ollama adapters.

use std::io::Read;
use std::net::SocketAddr;
use std::time::Duration;

use ureq::config::ConfigBuilder;
use ureq::typestate::{AgentScope, WithBody};
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::types::{ChatEvent, ProviderError, ResponseHeaders};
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
    ureq::Agent::new_with_config(configure(lumen_common::net_proxy::apply(builder)).build())
}

/// Resolver that answers every name with a pre-validated address list. Built from the addresses
/// returned by DNS validation, so a request cannot be redirected by a second lookup.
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

/// A ureq agent that connects only to `addrs` instead of resolving names again.
pub(crate) fn pinned_agent(
    configure: impl FnOnce(ConfigBuilder<AgentScope>) -> ConfigBuilder<AgentScope>,
    addrs: &[SocketAddr],
) -> ureq::Agent {
    let builder = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .build(),
        )
        .http_status_as_error(false);
    // Pinned to pre-validated addresses: a relay would resolve the target itself.
    let builder = lumen_common::net_proxy::direct(builder);
    ureq::Agent::with_parts(
        configure(builder).build(),
        DefaultConnector::default(),
        PinnedResolver {
            addrs: addrs.to_vec(),
        },
    )
}

/// Read the first present header among `names` (case-insensitive), trimmed and bounded.
fn header_text(headers: &ureq::http::HeaderMap, names: &[&str]) -> Option<String> {
    for name in names {
        if let Some(value) = headers.get(*name)
            && let Ok(text) = value.to_str()
        {
            let text = text.trim();
            if !text.is_empty() {
                return Some(text.chars().take(256).collect());
            }
        }
    }
    None
}

fn header_u64(headers: &ureq::http::HeaderMap, names: &[&str]) -> Option<u64> {
    let text = header_text(headers, names)?;
    let digits: String = text.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

/// Parse a reset value: absolute unix seconds/milliseconds, an RFC 3339 timestamp, or a relative
/// duration such as `6m0s` / `45s` / `500ms` counted from `now`.
fn parse_rate_reset(raw: &str, now: u64) -> Option<u64> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(number) = raw.parse::<u64>() {
        return Some(if number >= 1_000_000_000_000 {
            number / 1000
        } else if number >= 1_000_000_000 {
            number
        } else {
            now.saturating_add(number)
        });
    }
    if let Some(at) = parse_rfc3339_secs(raw) {
        return Some(at);
    }
    parse_duration_secs(raw).map(|secs| now.saturating_add(secs))
}

fn parse_duration_secs(raw: &str) -> Option<u64> {
    let mut total = 0u64;
    let mut number = 0u64;
    let mut digits = false;
    let mut unit = String::new();
    let mut saw_unit = false;
    for ch in raw.chars() {
        if ch.is_ascii_digit() {
            number = number
                .saturating_mul(10)
                .saturating_add(u64::from(ch as u8 - b'0'));
            digits = true;
        } else if ch.is_ascii_alphabetic() {
            if !digits {
                return None;
            }
            unit.push(ch.to_ascii_lowercase());
            if matches!(unit.as_str(), "ms" | "s" | "m" | "h" | "d") {
                let factor = match unit.as_str() {
                    "ms" => 0,
                    "s" => 1,
                    "m" => 60,
                    "h" => 3600,
                    _ => 86_400,
                };
                let seconds = if factor == 0 {
                    0
                } else {
                    number.saturating_mul(factor)
                };
                total = total.saturating_add(seconds);
                number = 0;
                digits = false;
                unit.clear();
                saw_unit = true;
            }
        } else {
            return None;
        }
    }
    if digits || !saw_unit {
        return None;
    }
    Some(total)
}

/// Minimal RFC 3339 parser (`YYYY-MM-DDTHH:MM:SS[.frac]Z` or `+HH:MM`), returning unix seconds.
fn parse_rfc3339_secs(raw: &str) -> Option<u64> {
    let bytes = raw.as_bytes();
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' {
        return None;
    }
    let year: i64 = raw.get(0..4)?.parse().ok()?;
    let month: u32 = raw.get(5..7)?.parse().ok()?;
    let day: u32 = raw.get(8..10)?.parse().ok()?;
    let hour: i64 = raw.get(11..13)?.parse().ok()?;
    let minute: i64 = raw.get(14..16)?.parse().ok()?;
    let second: i64 = raw.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }
    let days = days_from_civil(year, month, day)?;
    let mut secs = days
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + minute * 60 + second)?;
    let tail = raw.get(19..)?;
    let tail = tail.trim_start_matches('.');
    // Skip fractional seconds up to the zone designator.
    let zone_at = tail.find(['Z', 'z', '+', '-'])?;
    let zone = &tail[zone_at..];
    if zone.eq_ignore_ascii_case("z") {
        return u64::try_from(secs).ok();
    }
    let sign = if zone.starts_with('+') { 1i64 } else { -1i64 };
    let (oh, om) = zone[1..].split_once(':')?;
    let offset = (oh.parse::<i64>().ok()? * 3600) + (om.parse::<i64>().ok()? * 60);
    secs -= sign * offset;
    u64::try_from(secs).ok()
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// Tracked headers from a provider response. Returns `None` when none were sent.
pub(crate) fn response_headers(headers: &ureq::http::HeaderMap) -> Option<ResponseHeaders> {
    let now = now_unix();
    let rate_limit_remaining = header_u64(
        headers,
        &[
            "x-ratelimit-remaining-requests",
            "x-ratelimit-remaining",
            "ratelimit-remaining",
            "anthropic-ratelimit-requests-remaining",
            "anthropic-ratelimit-tokens-remaining",
        ],
    );
    let rate_limit_limit = header_u64(
        headers,
        &[
            "x-ratelimit-limit-requests",
            "x-ratelimit-limit",
            "ratelimit-limit",
            "anthropic-ratelimit-requests-limit",
            "anthropic-ratelimit-tokens-limit",
        ],
    );
    let rate_limit_reset = header_text(
        headers,
        &[
            "x-ratelimit-reset-requests",
            "x-ratelimit-reset",
            "ratelimit-reset",
            "anthropic-ratelimit-requests-reset",
            "anthropic-ratelimit-tokens-reset",
        ],
    )
    .and_then(|raw| parse_rate_reset(&raw, now));
    let retry_after_secs = header_u64(headers, &["retry-after"]);
    let request_id = header_text(
        headers,
        &[
            "x-request-id",
            "request-id",
            "x-amzn-requestid",
            "anthropic-request-id",
            "openai-request-id",
            "x-correlation-id",
        ],
    );
    let parsed = ResponseHeaders {
        rate_limit_remaining,
        rate_limit_limit,
        rate_limit_reset,
        retry_after_secs,
        request_id,
    };
    (!parsed.is_empty()).then_some(parsed)
}

/// Emit captured provider headers as a [`ChatEvent`] when the response carried any.
pub(crate) fn emit_response_headers(
    headers: &ureq::http::HeaderMap,
    emit: &mut dyn FnMut(ChatEvent),
) {
    if let Some(parsed) = response_headers(headers) {
        emit(ChatEvent::ResponseHeaders(parsed));
    }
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
pub(crate) fn send_json<B: serde::Serialize + ?Sized>(
    builder: ureq::RequestBuilder<WithBody>,
    body: &B,
) -> Result<ureq::http::Response<ureq::Body>, ProviderError> {
    builder
        .send_json(body)
        .map_err(|err| ProviderError::Request(Box::new(err)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_values_parse_as_absolute_relative_and_rfc3339() {
        assert_eq!(parse_rate_reset("1760000000", 100), Some(1_760_000_000));
        assert_eq!(parse_rate_reset("1760000000000", 100), Some(1_760_000_000));
        assert_eq!(parse_rate_reset("45s", 100), Some(145));
        assert_eq!(parse_rate_reset("1m30s", 100), Some(190));
        assert_eq!(parse_rate_reset("2h", 100), Some(7300));
        assert_eq!(
            parse_rate_reset("2025-10-09T08:53:20Z", 0),
            Some(1_760_000_000)
        );
        assert_eq!(
            parse_rate_reset("2025-10-09T10:53:20+02:00", 0),
            Some(1_760_000_000)
        );
        assert_eq!(parse_rate_reset("soon", 100), None);
    }

    #[test]
    fn response_headers_read_known_names_and_ignore_absent_ones() {
        let mut headers = ureq::http::HeaderMap::new();
        headers.insert("x-ratelimit-remaining", "12".parse().unwrap());
        headers.insert("x-request-id", "abc".parse().unwrap());
        let parsed = response_headers(&headers).unwrap();
        assert_eq!(parsed.rate_limit_remaining, Some(12));
        assert_eq!(parsed.request_id.as_deref(), Some("abc"));
        assert_eq!(parsed.rate_limit_reset, None);
        assert!(response_headers(&ureq::http::HeaderMap::new()).is_none());
    }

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
