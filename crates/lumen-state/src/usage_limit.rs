//! The usage-limit banner above the composer: a provider answered 402/429 (usage limit or rate
//! limit), so the chat says when the limit lifts and offers to continue by itself.
//!
//! The reset time comes from the provider's own rate-limit headers (`Retry-After`, the window
//! reset) captured with the failing response; the used share from `remaining` over `limit`.

use lumen_provider::{Failure, FailureCause};

use crate::State;
use lumen_i18n::{Arg, Language};

/// Headers older than this at failure time belong to an earlier response, not the failing one.
const HEADERS_FRESH_SECS: u64 = 120;
/// Most seconds a `Retry-After` is trusted for (a day).
const MAX_RETRY_SECS: u64 = 86_400;

/// Why the provider refused the turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageLimitKind {
    /// HTTP 429 or "rate limit": a short window.
    Rate,
    /// HTTP 402 or "usage limit": the plan's allowance is spent.
    Usage,
}

/// Where the limit stands now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageLimitPhase {
    /// The provider named no reset time.
    Unknown,
    /// The reset lies ahead.
    Waiting,
    /// The reset passed: the agent has usage again.
    Ready,
}

/// A limit hit on one chat session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UsageLimitNotice {
    /// Provider and model of the turn that was refused.
    model: Option<(String, String)>,
    session_id: String,
    agent: String,
    kind: UsageLimitKind,
    /// Unix seconds when usage returns.
    back_at: Option<u64>,
    used_percent: Option<u8>,
    raw: String,
    /// Send "continue" when the limit lifts.
    auto_continue: bool,
    /// Minutes east of UTC the local clock shows at `back_at`, which daylight saving can set
    /// apart from today's offset.
    reset_offset_minutes: i32,
    /// Day number (local) the notice was raised on; a later reset names its date.
    noted_day: i64,
    dismissed: bool,
    /// The More menu is open.
    menu_open: bool,
}

/// What the banner draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageLimitView {
    pub agent: String,
    pub kind: UsageLimitKind,
    pub phase: UsageLimitPhase,
    /// "Back at 10:45 PM", "Back on Dec 22 at 10:45 PM" or "Ready to continue"; empty when unknown.
    pub status: String,
    /// Share of the window already used (0..=100), when the headers state it.
    pub used_percent: Option<u8>,
    pub auto_continue: bool,
    /// The provider's raw error text.
    pub raw: String,
}

/// The limit kind a failure is, if it is one.
pub(crate) fn classify_limit(failure: &Failure) -> Option<UsageLimitKind> {
    match failure.cause {
        FailureCause::UsageLimit => Some(UsageLimitKind::Usage),
        FailureCause::RateLimit => Some(UsageLimitKind::Rate),
        FailureCause::Auth
        | FailureCause::Cancelled
        | FailureCause::Server
        | FailureCause::Certificate
        | FailureCause::Other => None,
    }
}

/// Used share of a window from the provider's `remaining` and `limit`.
pub(crate) fn used_percent(remaining: Option<u64>, limit: Option<u64>) -> Option<u8> {
    let (remaining, limit) = (remaining?, limit?);
    if limit == 0 {
        return None;
    }
    let used = limit.saturating_sub(remaining.min(limit));
    Some(((used * 100 + limit / 2) / limit).min(100) as u8)
}

/// Days since 1970-01-01 of `unix` in a zone `offset_minutes` east of UTC.
fn local_day(unix: u64, offset_minutes: i32) -> i64 {
    (unix as i64 + i64::from(offset_minutes) * 60).div_euclid(86_400)
}

/// Clock time of `unix` in the zone, in the language's habit: "10:45 PM" or "오후 10:45".
pub(crate) fn clock_label(language: Language, unix: u64, offset_minutes: i32) -> String {
    let minutes = (unix as i64 + i64::from(offset_minutes) * 60)
        .rem_euclid(86_400)
        .div_euclid(60);
    let hour = u32::try_from(minutes / 60).unwrap_or(0);
    let minute = u32::try_from(minutes % 60).unwrap_or(0);
    lumen_i18n::format_clock(language, hour, minute)
}

impl UsageLimitNotice {
    /// Build a notice from the provider error and the headers that came with it.
    pub(crate) fn new(
        session_id: String,
        agent: String,
        raw: &str,
        kind: UsageLimitKind,
        headers: Option<(&lumen_provider::ResponseHeaders, u64)>,
        now: u64,
        offset_at: impl Fn(i64) -> i32,
    ) -> Self {
        let offset_of = |unix: u64| offset_at(i64::try_from(unix).unwrap_or(i64::MAX));
        let mut back_at = None;
        let mut used = None;
        if let Some((headers, received)) = headers
            && now.saturating_sub(received) <= HEADERS_FRESH_SECS
        {
            back_at = headers
                .retry_after_secs
                .map(|secs| received + secs.min(MAX_RETRY_SECS))
                .or(headers.rate_limit_reset.filter(|reset| *reset > received));
            used = used_percent(headers.rate_limit_remaining, headers.rate_limit_limit);
        }
        Self {
            session_id,
            agent,
            kind,
            back_at,
            used_percent: used,
            raw: raw.to_owned(),
            auto_continue: false,
            reset_offset_minutes: offset_of(back_at.unwrap_or(now)),
            noted_day: local_day(now, offset_of(now)),
            dismissed: false,
            menu_open: false,
            model: None,
        }
    }

    /// A notice with a fixed reset, for scenes: the day it was raised is the reset's own day.
    pub(crate) fn fixed(
        session_id: String,
        agent: String,
        raw: &str,
        kind: UsageLimitKind,
        back_at: u64,
        used_percent: Option<u8>,
    ) -> Self {
        Self {
            session_id,
            agent,
            kind,
            back_at: Some(back_at),
            used_percent,
            raw: raw.to_owned(),
            auto_continue: false,
            reset_offset_minutes: 0,
            noted_day: local_day(back_at, 0),
            dismissed: false,
            menu_open: false,
            model: None,
        }
    }

    pub(crate) fn phase(&self, now: u64) -> UsageLimitPhase {
        match self.back_at {
            None => UsageLimitPhase::Unknown,
            Some(at) if now >= at => UsageLimitPhase::Ready,
            Some(_) => UsageLimitPhase::Waiting,
        }
    }

    pub(crate) fn view(&self, language: Language, now: u64) -> UsageLimitView {
        let phase = self.phase(now);
        let status = match (phase, self.back_at) {
            (UsageLimitPhase::Waiting, Some(at)) => {
                let clock = clock_label(language, at, self.reset_offset_minutes);
                if local_day(at, self.reset_offset_minutes) == self.noted_day {
                    lumen_i18n::text_args(
                        language,
                        "chat.usage_limit.back_at",
                        &[("time", Arg::Str(&clock))],
                    )
                } else {
                    let date = lumen_i18n::format_date(
                        language,
                        at as i64 + i64::from(self.reset_offset_minutes) * 60,
                    );
                    lumen_i18n::text_args(
                        language,
                        "chat.usage_limit.back_on",
                        &[("date", Arg::Str(&date)), ("time", Arg::Str(&clock))],
                    )
                }
            }
            (UsageLimitPhase::Ready, _) => lumen_i18n::text(language, "chat.usage_limit.ready"),
            _ => String::new(),
        };
        UsageLimitView {
            agent: self.agent.clone(),
            kind: self.kind,
            phase,
            status,
            used_percent: self.used_percent,
            auto_continue: self.auto_continue,
            raw: self.raw.clone(),
        }
    }
}

impl State {
    /// Remember that the provider refused the failing turn for a limit. A non-limit failure
    /// leaves the banner alone.
    pub(crate) fn note_usage_limit(&mut self, session_id: &str, agent: &str, failure: &Failure) {
        let Some(kind) = classify_limit(failure) else {
            return;
        };
        let headers = self
            .models
            .provider_headers
            .by_chat
            .get(session_id)
            .cloned();
        let now = self.display_now_secs();
        let mut notice = UsageLimitNotice::new(
            session_id.to_owned(),
            agent.to_owned(),
            &failure.message,
            kind,
            headers
                .as_ref()
                .map(|(headers, received)| (headers, *received)),
            now,
            crate::notify::local_utc_offset_minutes_at,
        );
        notice.auto_continue = self.pane_prefs().continue_after_limit;
        notice.model = self
            .chat
            .turn
            .chat(session_id)
            .and_then(|machine| machine.current())
            .map(|run| (run.provider.clone(), run.model.clone()));
        self.put_usage_notice(notice);
        if self.pane_prefs().auto_switch_account && self.accounts_profile_count() >= 2 {
            self.accounts_cycle_profile();
        }
    }

    /// Scene hook: a limit hit with a fixed reset on the active session.
    pub(crate) fn scene_usage_limit(&mut self, back_at: u64, used_percent: u8) {
        let Some(session_id) = self.active_session().map(|session| session.id.clone()) else {
            return;
        };
        let agent = self.provider_agent_label();
        self.put_usage_notice(UsageLimitNotice::fixed(
            session_id,
            agent,
            "HTTP 429: rate limit reached",
            UsageLimitKind::Rate,
            back_at,
            Some(used_percent),
        ));
    }

    fn put_usage_notice(&mut self, notice: UsageLimitNotice) {
        self.drop_usage_notice(&notice.session_id);
        self.models.provider_headers.notices.push(notice);
    }

    /// Forget the limit of chat `session`: it moved on.
    pub(crate) fn drop_usage_notice(&mut self, session: &str) {
        self.models
            .provider_headers
            .notices
            .retain(|notice| notice.session_id != session);
    }

    fn notice_here(&self) -> Option<&UsageLimitNotice> {
        let id = &self.active_session()?.id;
        self.models
            .provider_headers
            .notices
            .iter()
            .find(|notice| notice.session_id == *id)
    }

    fn notice_here_mut(&mut self) -> Option<&mut UsageLimitNotice> {
        let id = self.active_session_id();
        self.models
            .provider_headers
            .notices
            .iter_mut()
            .find(|notice| notice.session_id == id)
    }

    /// The banner to draw: only while the failed turn is still the last thing in the chat that
    /// raised it, so a new message hides it and another chat never shows it.
    pub fn usage_limit(&self) -> Option<UsageLimitView> {
        let notice = self.notice_here()?;
        if notice.dismissed {
            return None;
        }
        let session = self.active_session()?;
        if !session.messages.last().is_some_and(|m| m.error) {
            return None;
        }
        Some(notice.view(lumen_i18n::current(), self.display_now_secs()))
    }

    /// Height the composer reserves for the banner.
    pub(crate) fn composer_banner_h(&self, lane_w: f32) -> f32 {
        let usage = if self.usage_limit().is_some() {
            crate::composer_field::USAGE_BANNER_H
        } else {
            0.0
        };
        usage + self.goal_banner_h(lane_w)
    }

    /// Hide the banner until the next limit hit.
    pub fn dismiss_usage_limit(&mut self) {
        if let Some(notice) = self.notice_here_mut() {
            notice.dismissed = true;
            notice.menu_open = false;
            self.mark_dirty();
        }
    }

    /// Whether the banner's More menu is open.
    pub fn usage_limit_menu_open(&self) -> bool {
        self.notice_here().is_some_and(|notice| notice.menu_open)
    }

    /// Open or close the banner's More menu.
    pub fn toggle_usage_limit_menu(&mut self) {
        if let Some(notice) = self.notice_here_mut() {
            notice.menu_open = !notice.menu_open;
            self.mark_dirty();
        }
    }

    /// Close the banner's More menu.
    pub fn close_usage_limit_menu(&mut self) {
        if let Some(notice) = self.notice_here_mut() {
            notice.menu_open = false;
            self.mark_dirty();
        }
    }

    /// Switch "continue when the limit lifts" on or off.
    pub fn toggle_usage_limit_auto_continue(&mut self) {
        if let Some(notice) = self.notice_here_mut() {
            notice.auto_continue = !notice.auto_continue;
            self.mark_dirty();
        }
    }

    /// Copy the provider's raw error text.
    pub fn copy_usage_limit_error(&mut self) {
        if let Some(raw) = self.notice_here().map(|n| n.raw.clone()) {
            self.copy_text(&raw, "error");
        }
    }

    /// Send "continue" now (the banner's Continue).
    pub fn continue_after_usage_limit(&mut self) -> bool {
        if self.usage_limit().is_none() {
            return false;
        }
        let id = self.active_session_id();
        let prompt = lumen_i18n::tr("chat.usage_limit.continue_prompt");
        let sent = self.send_prompt_text(&prompt);
        if sent {
            self.drop_usage_notice(&id);
        }
        sent
    }

    /// Fire a scheduled continue, in the chat that hit the limit, once it has lifted and that
    /// chat may start a turn.
    pub(crate) fn usage_limit_tick(&mut self) -> bool {
        let now = self.display_now_secs();
        let Some(id) = self
            .models
            .provider_headers
            .notices
            .iter()
            .filter(|notice| {
                notice.auto_continue
                    && !notice.dismissed
                    && notice.phase(now) == UsageLimitPhase::Ready
            })
            .map(|notice| notice.session_id.clone())
            .find(|id| {
                let folder = (!self.session_on_screen(id)).then(|| self.turn_folder(id));
                self.turn_admission(id, folder.as_deref()).is_ok()
            })
        else {
            return false;
        };
        let index = self.chats.session_position(&id).filter(|index| {
            self.chats
                .sessions
                .get(*index)
                .and_then(|session| session.messages.last())
                .is_some_and(|message| message.error)
        });
        let Some(index) = index else {
            self.drop_usage_notice(&id);
            return false;
        };
        let prompt = lumen_i18n::tr("chat.usage_limit.continue_prompt");
        let pin = self
            .models
            .provider_headers
            .notices
            .iter()
            .find(|notice| notice.session_id == id)
            .and_then(|notice| notice.model.clone());
        let sent = self.with_pinned_model(pin.as_ref(), |state| {
            if state.session_on_screen(&id) {
                state.send_prompt_text(&prompt)
            } else {
                let folder = state.turn_folder(&id);
                state.start_remote_chat(index, prompt, folder)
            }
        });
        if sent {
            self.drop_usage_notice(&id);
        } else if let Some(notice) = self
            .models
            .provider_headers
            .notices
            .iter_mut()
            .find(|notice| notice.session_id == id)
        {
            // Sending failed for a reason waiting will not fix: stop retrying every tick.
            notice.auto_continue = false;
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_provider::ResponseHeaders;

    fn notice(headers: Option<(&ResponseHeaders, u64)>, now: u64, offset: i32) -> UsageLimitNotice {
        UsageLimitNotice::new(
            "s1".into(),
            "Codex".into(),
            "HTTP 429: slow down",
            UsageLimitKind::Rate,
            headers,
            now,
            move |_| offset,
        )
    }

    #[test]
    fn classifies_provider_errors() {
        let kind = |text: &str| classify_limit(&Failure::from(text));
        assert_eq!(kind("API error: HTTP 402: x"), Some(UsageLimitKind::Usage));
        assert_eq!(kind("usage_limit_reached"), Some(UsageLimitKind::Usage));
        assert_eq!(kind("HTTP 429: slow"), Some(UsageLimitKind::Rate));
        assert_eq!(kind("rate limit reached"), Some(UsageLimitKind::Rate));
        assert_eq!(kind("HTTP 500: boom"), None);
        assert_eq!(kind("dns failure"), None);
        // Digits inside another failure are not a status: no account is switched for them.
        assert_eq!(kind("API error: HTTP 500: request id req_8429f"), None);
        assert_eq!(kind("request req_429 failed"), None);
    }

    #[test]
    fn reset_prefers_retry_after_over_the_window_reset() {
        let headers = ResponseHeaders {
            retry_after_secs: Some(90),
            rate_limit_reset: Some(5_000),
            ..ResponseHeaders::default()
        };
        let notice = notice(Some((&headers, 1_000)), 1_010, 0);
        assert_eq!(notice.back_at, Some(1_090));
        let window = ResponseHeaders {
            rate_limit_reset: Some(5_000),
            ..ResponseHeaders::default()
        };
        assert_eq!(notice_back(&window), Some(5_000));
        let past = ResponseHeaders {
            rate_limit_reset: Some(500),
            ..ResponseHeaders::default()
        };
        assert_eq!(notice_back(&past), None);
    }

    fn notice_back(headers: &ResponseHeaders) -> Option<u64> {
        notice(Some((headers, 1_000)), 1_010, 0).back_at
    }

    #[test]
    fn phase_follows_the_clock() {
        let notice = UsageLimitNotice::fixed(
            "s1".into(),
            "Codex".into(),
            "HTTP 429",
            UsageLimitKind::Rate,
            1_000,
            None,
        );
        assert_eq!(notice.phase(999), UsageLimitPhase::Waiting);
        assert_eq!(notice.phase(1_000), UsageLimitPhase::Ready);
    }

    /// US Pacific around its 2026 changes: PDT from 8 March 10:00 to 1 November 09:00 UTC.
    fn pacific(unix: i64) -> i32 {
        if (1_772_964_000..1_793_523_600).contains(&unix) {
            -420
        } else {
            -480
        }
    }

    fn label(now: u64, reset: u64) -> String {
        let headers = ResponseHeaders {
            rate_limit_reset: Some(reset),
            ..ResponseHeaders::default()
        };
        UsageLimitNotice::new(
            "s1".into(),
            "Codex".into(),
            "HTTP 429",
            UsageLimitKind::Rate,
            Some((&headers, now)),
            now,
            pacific,
        )
        .view(Language::En, now)
        .status
    }

    #[test]
    fn the_reset_reads_in_the_offset_of_the_reset_instant() {
        // Raised 31 October 17:00 PDT; 1 November 18:00 UTC is 10:00 PST, not 11:00.
        assert_eq!(
            label(1_793_491_200, 1_793_556_000),
            "Back on Nov 1, 2026 at 10:00 AM"
        );
        // Raised 7 March 16:00 PST; 8 March 18:00 UTC is 11:00 PDT, not 10:00.
        assert_eq!(
            label(1_772_928_000, 1_772_992_800),
            "Back on Mar 8, 2026 at 11:00 AM"
        );
        // 2 November 07:30 UTC is still 1 November in PST: the date changes with the offset.
        assert_eq!(
            label(1_793_502_000, 1_793_604_600),
            "Back on Nov 1, 2026 at 11:30 PM"
        );
    }
}
