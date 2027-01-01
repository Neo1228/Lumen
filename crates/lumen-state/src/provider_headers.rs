//! Last provider HTTP response headers (rate limit, reset, retry-after, request id) captured from
//! the adapters and shown in the Accounts pane and the composer footer tooltip.

use std::collections::BTreeMap;
use std::path::Path;

use lumen_provider::ResponseHeaders;
use serde::{Deserialize, Serialize};

use crate::State;

/// Last captured response headers and when they arrived.
#[derive(Clone, Debug, Default)]
pub(crate) struct ProviderHeadersState {
    headers: Option<ResponseHeaders>,
    received_at: u64,
    /// The headers of each chat's latest turn: a limit banner must not quote another chat's.
    pub(crate) by_chat: BTreeMap<String, (ResponseHeaders, u64)>,
    /// The newest window an earlier run stored, read once when nothing newer has arrived.
    stored: std::sync::OnceLock<Option<Window>>,
    /// The usage-limit banner raised by the last 402/429 turn.
    pub(crate) notices: Vec<crate::usage_limit::UsageLimitNotice>,
}

/// The last rate limit window of each provider, kept beside the usage ledger.
const WINDOWS_FILE: &str = "rate-limits.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Window {
    headers: ResponseHeaders,
    received_at: u64,
}

/// An unreadable file holds nothing: the next response rewrites it.
fn stored_windows(data_dir: &Path) -> BTreeMap<String, Window> {
    // lossy-read: a cache the next response rewrites.
    std::fs::read(data_dir.join(WINDOWS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Short relative duration for reset windows and ages.
#[must_use]
pub(crate) fn format_span(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        let minutes = seconds / 60;
        let rest = seconds % 60;
        if rest == 0 {
            format!("{minutes}m")
        } else {
            format!("{minutes}m {rest}s")
        }
    } else if seconds < 86_400 {
        let hours = seconds / 3600;
        let rest = (seconds % 3600) / 60;
        if rest == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {rest}m")
        }
    } else {
        let days = seconds / 86_400;
        let rest = (seconds % 86_400) / 3600;
        if rest == 0 {
            format!("{days}d")
        } else {
            format!("{days}d {rest}h")
        }
    }
}

/// One-line compact summary for the composer footer chip and tooltip.
#[must_use]
pub(crate) fn headers_summary(headers: &ResponseHeaders, now: u64) -> String {
    let mut parts: Vec<String> = Vec::new();
    match (headers.rate_limit_remaining, headers.rate_limit_limit) {
        (Some(remaining), Some(limit)) => parts.push(lumen_i18n::tr_with(
            "korean.provider.left",
            &[("remaining", &remaining), ("limit", &limit)],
        )),
        (Some(remaining), None) => parts.push(lumen_i18n::tr_with(
            "korean.provider.left_2",
            &[("remaining", &remaining)],
        )),
        (None, Some(limit)) => parts.push(lumen_i18n::tr_with(
            "korean.provider.limit",
            &[("limit", &limit)],
        )),
        (None, None) => {}
    }
    if let Some(reset) = headers.rate_limit_reset {
        if reset > now {
            parts.push(lumen_i18n::tr_with(
                "korean.provider.resets_in",
                &[("span", &format_span(reset - now))],
            ));
        } else {
            parts.push(lumen_i18n::tr("korean.provider.window_reset"));
        }
    }
    if let Some(retry) = headers.retry_after_secs {
        parts.push(lumen_i18n::tr_with(
            "korean.provider.retry_in_s",
            &[("seconds", &retry.min(86_400))],
        ));
    }
    if let Some(id) = headers.request_id.as_deref() {
        parts.push(lumen_i18n::tr_with(
            "korean.provider.request",
            &[("id", &id)],
        ));
    }
    parts.join(" · ")
}

/// Multi-part detail for the Accounts pane row.
#[must_use]
pub(crate) fn headers_detail(headers: &ResponseHeaders, now: u64) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(remaining) = headers.rate_limit_remaining {
        match headers.rate_limit_limit {
            Some(limit) => parts.push(lumen_i18n::tr_with(
                "korean.provider.rate_limit_remaining_of",
                &[("remaining", &remaining), ("limit", &limit)],
            )),
            None => parts.push(lumen_i18n::tr_with(
                "korean.provider.rate_limit_remaining",
                &[("remaining", &remaining)],
            )),
        }
    } else if let Some(limit) = headers.rate_limit_limit {
        parts.push(lumen_i18n::tr_with(
            "korean.provider.rate_limit_limit",
            &[("limit", &limit)],
        ));
    }
    if let Some(reset) = headers.rate_limit_reset {
        if reset > now {
            parts.push(lumen_i18n::tr_with(
                "korean.provider.resets_in_2",
                &[("span", &format_span(reset - now))],
            ));
        } else {
            parts.push(lumen_i18n::tr_with(
                "korean.provider.reset_ago",
                &[("span", &format_span(now - reset))],
            ));
        }
    }
    if let Some(retry) = headers.retry_after_secs {
        parts.push(lumen_i18n::tr_with(
            "korean.provider.retry_after_s",
            &[("seconds", &retry.min(86_400))],
        ));
    }
    if let Some(id) = headers.request_id.as_deref() {
        parts.push(lumen_i18n::tr_with(
            "korean.provider.request_id_2",
            &[("id", &id)],
        ));
    }
    parts.join(" · ")
}

impl State {
    /// Store the newest response headers from a provider turn.
    pub(crate) fn record_provider_headers(&mut self, headers: ResponseHeaders) {
        let now = self.display_now_secs();
        self.models.provider_headers.headers = Some(headers);
        self.models.provider_headers.received_at = now;
    }

    /// Headers of chat `session`'s turn: the footer's newest and that chat's own.
    pub(crate) fn record_chat_headers(&mut self, session: &str, headers: ResponseHeaders) {
        let now = self.display_now_secs();
        self.keep_window(session, &headers, now);
        self.models
            .provider_headers
            .by_chat
            .insert(session.to_owned(), (headers.clone(), now));
        self.record_provider_headers(headers);
    }

    /// Last captured response headers, if any.
    pub fn provider_headers(&self) -> Option<&ResponseHeaders> {
        self.latest_window().map(|(headers, _)| headers)
    }

    /// Compact footer tooltip text for the last provider response headers.
    pub fn provider_headers_tooltip(&self) -> Option<String> {
        let (headers, received_at) = self.latest_window()?;
        let now = self.display_now_secs();
        let summary = headers_summary(headers, now);
        if summary.is_empty() {
            return None;
        }
        let age = now.saturating_sub(received_at);
        Some(lumen_i18n::tr_with(
            "korean.provider.received_ago",
            &[("summary", &summary), ("age", &format_span(age))],
        ))
    }

    /// Compact chip label for the footer: remaining count when sent, else `429` retry hint,
    /// else the request id tail.
    pub fn provider_headers_chip(&self) -> Option<String> {
        let headers = self.provider_headers()?;
        if let Some(remaining) = headers.rate_limit_remaining {
            return Some(match headers.rate_limit_limit {
                Some(limit) => format!("{remaining}/{limit}"),
                None => lumen_i18n::tr_with("korean.provider.left_2", &[("remaining", &remaining)]),
            });
        }
        if let Some(retry) = headers.retry_after_secs {
            return Some(lumen_i18n::tr_with(
                "korean.provider.retry_s",
                &[("seconds", &retry)],
            ));
        }
        headers
            .request_id
            .as_ref()
            .map(|_| lumen_i18n::tr("korean.provider.request_id"))
    }

    /// Accounts pane detail row for the last provider response headers.
    pub fn provider_headers_detail(&self) -> Option<String> {
        let (headers, received_at) = self.latest_window()?;
        let now = self.display_now_secs();
        let detail = headers_detail(headers, now);
        if detail.is_empty() {
            return None;
        }
        let age = now.saturating_sub(received_at);
        Some(lumen_i18n::tr_with(
            "korean.provider.received_ago",
            &[("summary", &detail), ("age", &format_span(age))],
        ))
    }

    /// The headers of this run's latest response, else the newest stored window.
    fn latest_window(&self) -> Option<(&ResponseHeaders, u64)> {
        let state = &self.models.provider_headers;
        if let Some(headers) = &state.headers {
            return Some((headers, state.received_at));
        }
        state
            .stored
            .get_or_init(|| {
                stored_windows(&self.host.data_dir)
                    .into_values()
                    .max_by_key(|window| window.received_at)
            })
            .as_ref()
            .map(|window| (&window.headers, window.received_at))
    }

    /// Keep the window `headers` state for the provider of chat `session`'s turn, so that it
    /// outlasts a restart. Headers without one change nothing.
    fn keep_window(&mut self, session: &str, headers: &ResponseHeaders, now: u64) {
        if headers.rate_limit_remaining.is_none() && headers.rate_limit_reset.is_none() {
            return;
        }
        let provider = self
            .chat
            .turn
            .chat(session)
            .and_then(|machine| machine.current())
            .map(|run| run.provider.clone())
            .filter(|provider| !provider.is_empty())
            .unwrap_or_else(|| self.models.provider.clone());
        let mut windows = stored_windows(&self.host.data_dir);
        windows.insert(
            provider,
            Window {
                headers: ResponseHeaders {
                    request_id: None,
                    ..headers.clone()
                },
                received_at: now,
            },
        );
        let written = serde_json::to_vec(&windows)
            .map_err(std::io::Error::other)
            .and_then(|text| {
                lumen_common::fs_atomic::write_atomic(&self.host.data_dir.join(WINDOWS_FILE), text)
            });
        if let Err(err) = written {
            self.host.note(err.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers() -> ResponseHeaders {
        ResponseHeaders {
            rate_limit_remaining: Some(42),
            rate_limit_limit: Some(60),
            rate_limit_reset: Some(1_000),
            retry_after_secs: None,
            request_id: Some("req-1".to_owned()),
        }
    }

    #[test]
    fn summaries_cover_rate_limit_reset_retry_and_request_id() {
        assert_eq!(
            headers_summary(&headers(), 940),
            "42/60 left · resets in 1m · request req-1"
        );
        let retry = ResponseHeaders {
            rate_limit_remaining: Some(0),
            rate_limit_limit: None,
            rate_limit_reset: Some(900),
            retry_after_secs: Some(5),
            request_id: None,
        };
        assert_eq!(
            headers_summary(&retry, 940),
            "0 left · window reset · retry in 5s"
        );
        assert_eq!(
            headers_detail(&headers(), 940),
            "Rate limit: 42 remaining of 60 · Resets in 1m · Request id: req-1"
        );
        assert_eq!(format_span(3_725), "1h 2m");
        assert_eq!(format_span(90), "1m 30s");
    }

    #[test]
    fn the_last_window_outlasts_a_restart() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-headers", "restart");
        let mut state =
            State::headless_with_data_dir(dir.to_path_buf(), crate::HeadlessRun::STORED);
        state.record_chat_headers("chat", headers());
        let again = State::headless_with_data_dir(dir.to_path_buf(), crate::HeadlessRun::STORED);
        let kept = again.provider_headers().expect("stored window");
        assert_eq!(kept.rate_limit_remaining, Some(42));
        assert_eq!(kept.request_id, None);
    }
}
