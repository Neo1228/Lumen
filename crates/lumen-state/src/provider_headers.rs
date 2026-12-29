//! Last provider HTTP response headers (rate limit, reset, retry-after, request id) captured from
//! the adapters and shown in the Accounts pane and the composer footer tooltip.

use std::collections::BTreeMap;

use lumen_provider::ResponseHeaders;

use crate::State;

/// Last captured response headers and when they arrived.
#[derive(Clone, Debug, Default)]
pub(crate) struct ProviderHeadersState {
    headers: Option<ResponseHeaders>,
    received_at: u64,
    /// The headers of each chat's latest turn: a limit banner must not quote another chat's.
    pub(crate) by_chat: BTreeMap<String, (ResponseHeaders, u64)>,
    /// The usage-limit banner raised by the last 402/429 turn.
    pub(crate) notices: Vec<crate::usage_limit::UsageLimitNotice>,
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
        (Some(remaining), Some(limit)) => parts.push(crate::i18n::tr_with(
            "korean.provider.left",
            &[("remaining", &remaining), ("limit", &limit)],
        )),
        (Some(remaining), None) => parts.push(crate::i18n::tr_with(
            "korean.provider.left_2",
            &[("remaining", &remaining)],
        )),
        (None, Some(limit)) => parts.push(crate::i18n::tr_with(
            "korean.provider.limit",
            &[("limit", &limit)],
        )),
        (None, None) => {}
    }
    if let Some(reset) = headers.rate_limit_reset {
        if reset > now {
            parts.push(crate::i18n::tr_with(
                "korean.provider.resets_in",
                &[("span", &format_span(reset - now))],
            ));
        } else {
            parts.push(crate::i18n::tr("korean.provider.window_reset"));
        }
    }
    if let Some(retry) = headers.retry_after_secs {
        parts.push(crate::i18n::tr_with(
            "korean.provider.retry_in_s",
            &[("seconds", &retry.min(86_400))],
        ));
    }
    if let Some(id) = headers.request_id.as_deref() {
        parts.push(crate::i18n::tr_with(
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
            Some(limit) => parts.push(crate::i18n::tr_with(
                "korean.provider.rate_limit_remaining_of",
                &[("remaining", &remaining), ("limit", &limit)],
            )),
            None => parts.push(crate::i18n::tr_with(
                "korean.provider.rate_limit_remaining",
                &[("remaining", &remaining)],
            )),
        }
    } else if let Some(limit) = headers.rate_limit_limit {
        parts.push(crate::i18n::tr_with(
            "korean.provider.rate_limit_limit",
            &[("limit", &limit)],
        ));
    }
    if let Some(reset) = headers.rate_limit_reset {
        if reset > now {
            parts.push(crate::i18n::tr_with(
                "korean.provider.resets_in_2",
                &[("span", &format_span(reset - now))],
            ));
        } else {
            parts.push(crate::i18n::tr_with(
                "korean.provider.reset_ago",
                &[("span", &format_span(now - reset))],
            ));
        }
    }
    if let Some(retry) = headers.retry_after_secs {
        parts.push(crate::i18n::tr_with(
            "korean.provider.retry_after_s",
            &[("seconds", &retry.min(86_400))],
        ));
    }
    if let Some(id) = headers.request_id.as_deref() {
        parts.push(crate::i18n::tr_with(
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
        self.models
            .provider_headers
            .by_chat
            .insert(session.to_owned(), (headers.clone(), now));
        self.record_provider_headers(headers);
    }

    /// Last captured response headers, if any.
    pub fn provider_headers(&self) -> Option<&ResponseHeaders> {
        self.models.provider_headers.headers.as_ref()
    }

    /// Compact footer tooltip text for the last provider response headers.
    pub fn provider_headers_tooltip(&self) -> Option<String> {
        let headers = self.models.provider_headers.headers.as_ref()?;
        let now = self.display_now_secs();
        let summary = headers_summary(headers, now);
        if summary.is_empty() {
            return None;
        }
        let age = now.saturating_sub(self.models.provider_headers.received_at);
        Some(crate::i18n::tr_with(
            "korean.provider.received_ago",
            &[("summary", &summary), ("age", &format_span(age))],
        ))
    }

    /// Compact chip label for the footer: remaining count when sent, else `429` retry hint,
    /// else the request id tail.
    pub fn provider_headers_chip(&self) -> Option<String> {
        let headers = self.models.provider_headers.headers.as_ref()?;
        if let Some(remaining) = headers.rate_limit_remaining {
            return Some(match headers.rate_limit_limit {
                Some(limit) => format!("{remaining}/{limit}"),
                None => {
                    crate::i18n::tr_with("korean.provider.left_2", &[("remaining", &remaining)])
                }
            });
        }
        if let Some(retry) = headers.retry_after_secs {
            return Some(crate::i18n::tr_with(
                "korean.provider.retry_s",
                &[("seconds", &retry)],
            ));
        }
        headers
            .request_id
            .as_ref()
            .map(|_| crate::i18n::tr("korean.provider.request_id"))
    }

    /// Accounts pane detail row for the last provider response headers.
    pub fn provider_headers_detail(&self) -> Option<String> {
        let headers = self.models.provider_headers.headers.as_ref()?;
        let now = self.display_now_secs();
        let detail = headers_detail(headers, now);
        if detail.is_empty() {
            return None;
        }
        let age = now.saturating_sub(self.models.provider_headers.received_at);
        Some(crate::i18n::tr_with(
            "korean.provider.received_ago",
            &[("summary", &detail), ("age", &format_span(age))],
        ))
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
}
