//! Provider failure wording for the transcript: one plain sentence per cause, then the raw detail.

use crate::i18n::Arg;

/// HTTP status inside a provider error string (`API error: HTTP 402: ...`).
fn http_status(raw: &str) -> Option<u16> {
    let at = raw.find("HTTP ")?;
    let digits: String = raw[at + 5..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Text shown in an errored assistant message. `agent` is the provider label.
pub(crate) fn friendly_error(raw: &str, agent: &str) -> String {
    let language = crate::i18n::current();
    friendly_error_in(language, raw, agent)
}

fn friendly_error_in(language: crate::Language, raw: &str, agent: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let status = http_status(raw);
    let lead = if status == Some(402)
        || lower.contains("usage_limit")
        || lower.contains("usage limit")
    {
        crate::i18n::text_args(
            language,
            "state.status.usage_limit",
            &[("agent", Arg::Str(agent))],
        )
    } else if status == Some(429) || lower.contains("rate limit") || lower.contains("rate-limit") {
        crate::i18n::text_args(
            language,
            "state.status.rate_limited",
            &[("agent", Arg::Str(agent))],
        )
    } else if matches!(status, Some(401 | 403)) {
        crate::i18n::text_args(
            language,
            "state.status.not_signed_in",
            &[("agent", Arg::Str(agent))],
        )
    } else if matches!(status, Some(500..=599)) {
        crate::i18n::text_args(
            language,
            "state.status.service_busy",
            &[("agent", Arg::Str(agent))],
        )
    } else if lower.contains("cancelled") {
        return crate::error_text::localize_in(language, raw);
    } else {
        // Localized before the trim: templates keep their closing period.
        let detail = crate::error_text::localize_in(language, raw);
        return crate::i18n::text_args(
            language,
            "state.status.response_failed",
            &[
                ("agent", Arg::Str(agent)),
                ("detail", Arg::Str(detail.trim_end_matches(['.', '。']))),
            ],
        );
    };
    format!("{lead}\n\n`{}`", raw.replace('`', "'"))
}
