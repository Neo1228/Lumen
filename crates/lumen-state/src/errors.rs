//! Provider failure wording for the transcript: one plain sentence per cause, then the raw detail.

use lumen_provider::{Failure, FailureCause};

use crate::i18n::Arg;

/// Text shown in an errored assistant message. `agent` is the provider label.
pub(crate) fn friendly_error(failure: &Failure, agent: &str) -> String {
    let language = crate::i18n::current();
    friendly_error_in(language, failure, agent)
}

fn friendly_error_in(language: crate::Language, failure: &Failure, agent: &str) -> String {
    let raw = failure.message.as_str();
    let key = match failure.cause {
        FailureCause::UsageLimit => "state.status.usage_limit",
        FailureCause::RateLimit => "state.status.rate_limited",
        FailureCause::Auth if failure.status.is_some() => "state.status.not_signed_in",
        FailureCause::Server => "state.status.service_busy",
        FailureCause::Cancelled => return crate::error_text::localize_in(language, raw),
        FailureCause::Auth | FailureCause::Other => {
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
        }
    };
    let lead = crate::i18n::text_args(language, key, &[("agent", Arg::Str(agent))]);
    format!("{lead}\n\n`{}`", raw.replace('`', "'"))
}
