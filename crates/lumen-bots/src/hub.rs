//! Events and access requests the bots raise, shared between the running bots and the UI.

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::claims::{ClaimCheck, Claims};
use crate::model::ConnectorKind;

/// Most events kept.
const EVENT_CAP: usize = 200;
/// Most distinct access requests kept.
const REQUEST_CAP: usize = 20;

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Started,
    Stopped,
    Connected,
    Received,
    Replied,
    Declined,
    Limited,
    Command,
    Error,
    ScheduleRun,
    LookAround,
    PrWatch,
    Webhook,
    Cleanup,
    Item,
    Tidy,
}

/// One entry of the activity log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotEvent {
    pub at: u64,
    pub bot_id: String,
    pub kind: EventKind,
    pub text: String,
}

/// Someone not on the allow-list asked the bot; the owner can allow them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRequest {
    pub bot_id: String,
    pub connector: ConnectorKind,
    pub chat: String,
    pub user: String,
    pub user_name: String,
    pub at: u64,
    pub count: u32,
}

/// Earlier messages of a chat that a connector will not deliver, to be told to the owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missed {
    pub bot_id: String,
    pub connector: ConnectorKind,
    pub chat: String,
    /// At least this many.
    pub count: usize,
}

/// The shared log.
#[derive(Debug, Default)]
pub struct Hub {
    events: Mutex<VecDeque<BotEvent>>,
    requests: Mutex<Vec<AccessRequest>>,
    claims: Mutex<Claims>,
    missed: Mutex<Vec<Missed>>,
}

impl Hub {
    /// Record an event (the oldest drops past the cap).
    pub fn record(&self, event: BotEvent) {
        if let Ok(mut events) = self.events.lock() {
            events.push_back(event);
            while events.len() > EVENT_CAP {
                events.pop_front();
            }
        }
    }

    /// Shorthand for [`Hub::record`].
    pub fn note(&self, bot_id: &str, kind: EventKind, text: impl Into<String>) {
        self.record(BotEvent {
            at: lumen_core::timeutil::now_secs(),
            bot_id: bot_id.to_owned(),
            kind,
            text: text.into(),
        });
    }

    /// The events of `bot_id` (all when `None`), oldest first.
    #[must_use]
    pub fn events(&self, bot_id: Option<&str>) -> Vec<BotEvent> {
        self.events
            .lock()
            .map(|events| {
                events
                    .iter()
                    .filter(|event| bot_id.is_none_or(|id| event.bot_id == id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Keep `missed` until the app words it.
    pub(crate) fn note_missed(&self, missed: Missed) {
        if let Ok(mut list) = self.missed.lock() {
            list.push(missed);
        }
    }

    /// The notices not worded yet; each is returned once.
    pub fn take_missed(&self) -> Vec<Missed> {
        self.missed
            .lock()
            .map(|mut list| std::mem::take(&mut *list))
            .unwrap_or_default()
    }

    /// Note that `request.user` asked in `request.chat`; repeats raise the count.
    pub(crate) fn request_access(&self, request: AccessRequest) {
        if let Ok(mut list) = self.requests.lock() {
            if let Some(existing) = list.iter_mut().find(|r| {
                r.bot_id == request.bot_id
                    && r.connector == request.connector
                    && r.user == request.user
                    && r.chat == request.chat
            }) {
                existing.count += 1;
                existing.at = request.at;
                return;
            }
            list.push(request);
            if list.len() > REQUEST_CAP {
                list.remove(0);
            }
        }
    }

    /// Pending access requests for `bot_id`, newest last.
    #[must_use]
    pub fn access_requests(&self, bot_id: &str) -> Vec<AccessRequest> {
        self.requests
            .lock()
            .map(|list| {
                list.iter()
                    .filter(|r| r.bot_id == bot_id)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Number of events for `bot_id` (or all events when `None`), without cloning them.
    #[must_use]
    pub fn event_count(&self, bot_id: Option<&str>) -> usize {
        self.events
            .lock()
            .map(|events| {
                events
                    .iter()
                    .filter(|event| bot_id.is_none_or(|id| event.bot_id == id))
                    .count()
            })
            .unwrap_or(0)
    }

    /// Number of pending access requests for `bot_id`, without cloning them.
    #[must_use]
    pub fn access_request_count(&self, bot_id: &str) -> usize {
        self.requests
            .lock()
            .map(|list| list.iter().filter(|r| r.bot_id == bot_id).count())
            .unwrap_or(0)
    }

    /// The bot's current Telegram pairing code (`pair NNNNNN`).
    pub fn telegram_claim_code(&self, bot_id: &str) -> String {
        self.claims
            .lock()
            .map(|mut claims| claims.current(bot_id, lumen_core::timeutil::now_secs()))
            .unwrap_or_default()
    }

    /// Check a Telegram `pair …` message against the bot's live code.
    pub(crate) fn check_telegram_claim(&self, bot_id: &str, text: &str) -> ClaimCheck {
        self.claims
            .lock()
            .map(|mut claims| claims.check(bot_id, text, lumen_core::timeutil::now_secs()))
            .unwrap_or(ClaimCheck::NotAGuess)
    }

    /// Drop the requests matching `bot_id`, `connector` and `user` (after allowing or denying).
    pub fn resolve_access(&self, bot_id: &str, connector: ConnectorKind, user: &str) {
        if let Ok(mut list) = self.requests.lock() {
            list.retain(|r| !(r.bot_id == bot_id && r.connector == connector && r.user == user));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_capped_and_filtered() {
        let hub = Hub::default();
        for n in 0..(EVENT_CAP + 10) {
            hub.note(
                if n % 2 == 0 { "a" } else { "b" },
                EventKind::Received,
                format!("{n}"),
            );
        }
        assert_eq!(hub.events(None).len(), EVENT_CAP);
        assert!(hub.events(Some("a")).iter().all(|e| e.bot_id == "a"));
    }

    #[test]
    fn repeated_requests_count_up_and_resolve() {
        let hub = Hub::default();
        let request = AccessRequest {
            bot_id: "b".into(),
            connector: ConnectorKind::Slack,
            chat: "C1".into(),
            user: "U1".into(),
            user_name: String::new(),
            at: 1,
            count: 1,
        };
        hub.request_access(request.clone());
        hub.request_access(AccessRequest { at: 5, ..request });
        let list = hub.access_requests("b");
        assert_eq!((list.len(), list[0].count, list[0].at), (1, 2, 5));
        hub.resolve_access("b", ConnectorKind::Slack, "U1");
        assert!(hub.access_requests("b").is_empty());
    }
}
