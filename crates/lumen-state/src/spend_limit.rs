//! Spending pauses: once a chat, or all chats of one local day, have cost more than the chosen
//! amount, the next turn waits until the person sends again. Queued follow-ups stay queued
//! meanwhile. A quiet notice comes first, at four fifths of the amount.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use lumen_core::fsutil::FileLock;
use lumen_core::session::MsgNotice;
use lumen_provider::ChatEvent;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::model::Msg;
use crate::status::StatusMessage;
use lumen_i18n::Arg;

/// Amounts the settings rows offer, in cents; 0 turns a pause off.
pub const SPEND_LIMIT_CHOICES: [u32; 5] = [0, 100, 500, 2_000, 10_000];

const DAY_FILE: &str = "spend-day.json";
/// Long enough for another window's read and write; the interface must not stall for longer.
const LOCK_WAIT: Duration = Duration::from_millis(500);

#[derive(Debug, Default)]
pub(crate) struct SpendPause {
    /// Spend each limit may reach before it pauses again, in cents, once it was allowed on.
    allowed: HashMap<String, u64>,
    /// The limit that was told it is reached; the next send is the answer.
    asked: Option<String>,
    /// Limits already warned about.
    warned: HashSet<String>,
    day: Option<DayTally>,
    /// Today's spend of this window that the shared tally does not hold yet.
    unsaved: Option<DayTally>,
    /// Provider and model of each spawned run, to price a report that names no cost.
    agent_models: HashMap<u32, (String, String)>,
    /// The chat with a cache miss that waits for its write count.
    pub(crate) open_break: Option<String>,
    /// Cache writes announced for a chat's next usage report.
    pub(crate) pending_write: Option<(String, u64)>,
}

/// What all chats of every window spent on one local day, as kept on disk.
#[derive(Debug, Default, Serialize, Deserialize)]
struct DayTally {
    day: String,
    usd: f64,
}

/// One limit that applies to a chat: its key, what was spent against it and its amount.
struct Limit {
    key: String,
    daily: bool,
    spent: u64,
    limit: u64,
    allowed: u64,
}

fn dollars(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

fn cents(usd: f64) -> u64 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a spend is small and never negative"
    )]
    let cents = (usd.max(0.0) * 100.0).floor() as u64;
    cents
}

fn local_day() -> String {
    let now = lumen_core::timeutil::now_secs();
    let offset = i64::from(crate::notify::local_utc_offset_minutes()) * 60;
    crate::stats::day_key(now.saturating_add_signed(offset))
}

impl State {
    pub fn set_session_spend_limit(&mut self, cents: u32) {
        self.edit_pane_prefs(|prefs| prefs.session_spend_limit_cents = cents);
    }

    pub fn set_daily_spend_limit(&mut self, cents: u32) {
        self.edit_pane_prefs(|prefs| prefs.daily_spend_limit_cents = cents);
    }

    /// What all chats spent today, in US dollars, as of the last look at the shared tally.
    #[must_use]
    pub fn spent_today_usd(&self) -> f64 {
        let today = local_day();
        [&self.chat.spend.day, &self.chat.spend.unsaved]
            .into_iter()
            .flatten()
            .filter(|tally| tally.day == today)
            .map(|tally| tally.usd)
            .sum()
    }

    /// Count one model call into the app's totals and today's spend. Every spend goes here.
    pub(crate) fn count_spend(&mut self, tokens: u64, cost_usd: f64) {
        self.chats.add_usage(tokens, cost_usd);
        self.sync_day_spend(cost_usd.max(0.0));
    }

    /// Read what every window has spent today and add `usd` to it, under a file lock so that no
    /// window overwrites another's. What cannot be written is kept and tried again.
    fn sync_day_spend(&mut self, usd: f64) {
        let today = local_day();
        let spend = &mut self.chat.spend;
        let owed = usd
            + spend
                .unsaved
                .take()
                .filter(|tally| tally.day == today)
                .map_or(0.0, |tally| tally.usd);
        let path = self.host.data_dir.join(DAY_FILE);
        let lock = FileLock::acquire(&path.with_extension("lock"), LOCK_WAIT);
        let mut stored: DayTally = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(|tally: &DayTally| tally.day == today)
            .unwrap_or_else(|| DayTally {
                day: today.clone(),
                usd: 0.0,
            });
        if owed > 0.0 {
            stored.usd += owed;
            let written = lock.is_some()
                && serde_json::to_vec(&stored)
                    .is_ok_and(|json| lumen_core::fsutil::write_private(&path, &json).is_ok());
            if !written {
                stored.usd -= owed;
                spend.unsaved = Some(DayTally {
                    day: today,
                    usd: owed,
                });
            }
        }
        spend.day = Some(stored);
    }

    pub(crate) fn note_agent_model(&mut self, run: u32, provider: &str, model: &str) {
        self.chat
            .spend
            .agent_models
            .insert(run, (provider.to_owned(), model.to_owned()));
    }

    /// Count a spawned run's usage report into the app's totals and today's spend. A report
    /// without a cost is priced from the table, here and in the event handed back.
    pub(crate) fn count_agent_spend(&mut self, run: u32, mut event: ChatEvent) -> ChatEvent {
        let (routed, input, cached, output, cost) = match &mut event {
            ChatEvent::Usage {
                input_tokens,
                cached_input_tokens,
                output_tokens,
                cost_usd,
            } => (
                None,
                *input_tokens,
                *cached_input_tokens,
                *output_tokens,
                cost_usd,
            ),
            ChatEvent::RoutedUsage {
                model,
                input_tokens,
                cached_input_tokens,
                output_tokens,
                cost_usd,
                ..
            } => (
                Some(model.as_str()),
                *input_tokens,
                *cached_input_tokens,
                *output_tokens,
                cost_usd,
            ),
            _ => return event,
        };
        if *cost <= 0.0
            && let Some((provider, model)) = self.chat.spend.agent_models.get(&run)
            && let Some(spec) = self
                .models
                .providers
                .find(provider, routed.unwrap_or(model))
        {
            *cost = spec.model_info().pricing.cost_usd(input, cached, output);
        }
        let cost = *cost;
        self.count_spend(input.saturating_add(output), cost);
        if let Some(chat) = self.fleet.chat_of(run).map(ToOwned::to_owned) {
            self.spend_warn(&chat);
        }
        event
    }

    /// The limits set for the chat at `index`, the chat's own first.
    fn spend_limits(&self, index: usize) -> impl Iterator<Item = Limit> {
        let prefs = self.pane_prefs();
        let session = self.chats.sessions.get(index);
        let chat = session
            .filter(|_| prefs.session_spend_limit_cents > 0)
            .map(|session| {
                let cost = self.transcript_totals(session).1;
                (
                    session.id.clone(),
                    false,
                    cents(cost),
                    prefs.session_spend_limit_cents,
                )
            });
        let day = (prefs.daily_spend_limit_cents > 0).then(|| {
            (
                format!("day:{}", local_day()),
                true,
                cents(self.spent_today_usd()),
                prefs.daily_spend_limit_cents,
            )
        });
        chat.into_iter()
            .chain(day)
            .map(|(key, daily, spent, limit)| {
                let limit = u64::from(limit);
                Limit {
                    allowed: self.chat.spend.allowed.get(&key).copied().unwrap_or(limit),
                    key,
                    daily,
                    spent,
                    limit,
                }
            })
    }

    /// True when the chat at `index` is paused; the first refusal says why in the transcript.
    pub(crate) fn spend_hold(&mut self, index: usize) -> bool {
        self.sync_day_spend(0.0);
        let Some(over) = self
            .spend_limits(index)
            .find(|limit| limit.spent >= limit.allowed)
        else {
            return false;
        };
        if self.chat.spend.asked.as_deref() != Some(over.key.as_str()) {
            self.chat.spend.asked = Some(over.key);
            let key = if over.daily {
                "shake.spend.day_paused"
            } else {
                "sidebar_home.spend.paused"
            };
            let text = lumen_i18n::tr_args(
                key,
                &[
                    ("spent", Arg::Str(&dollars(over.spent))),
                    ("limit", Arg::Str(&dollars(over.limit))),
                ],
            );
            self.push_assistant_error(text);
            if let Some(row) = self
                .active_session_mut()
                .and_then(|session| session.messages.last_mut())
            {
                row.notice = Some(MsgNotice::SpendPause);
            }
            self.save();
        }
        true
    }

    /// Whether `msg` is the row that says spending is paused.
    #[must_use]
    pub fn is_spend_pause(msg: &Msg) -> bool {
        msg.notice == Some(MsgNotice::SpendPause)
    }

    /// "Continue" on the pause row of the chat on screen: allow one more limit's worth, drop the
    /// row and send what was held back.
    pub fn spend_continue(&mut self) {
        let index = self.active_index();
        let Some(session) = self.chats.sessions.get_mut(index) else {
            return;
        };
        if !session.messages.last().is_some_and(Self::is_spend_pause) {
            return;
        }
        session.messages.pop();
        let id = session.id.clone();
        let at = session.messages.len();
        self.transcript_cut(at);
        self.sync_day_spend(0.0);
        // The row may come from an earlier run of the app, which remembers no question.
        let asked = self
            .spend_limits(index)
            .find(|limit| limit.spent >= limit.allowed)
            .map(|over| over.key);
        self.chat.spend.asked = asked;
        self.spend_confirm(index);
        self.save();
        if self
            .chat
            .turn
            .queue
            .iter()
            .any(|pending| pending.session.as_deref() == Some(id.as_str()))
        {
            self.drain_pending_prompt();
        } else if !self.composer.draft.trim().is_empty() {
            self.submit();
        } else if self.can_retry_last_turn() {
            self.retry_last_turn();
        }
    }

    /// The person sent again after being told: allow one more limit's worth.
    pub(crate) fn spend_confirm(&mut self, index: usize) {
        let Some(over) = self
            .spend_limits(index)
            .find(|limit| limit.spent >= limit.allowed)
        else {
            return;
        };
        if self.chat.spend.asked.as_deref() == Some(over.key.as_str()) {
            self.chat.spend.asked = None;
            self.chat
                .spend
                .allowed
                .insert(over.key, over.spent.saturating_add(over.limit));
        }
    }

    /// Say once, in the status line, that a limit of chat `id` is nearly reached.
    pub(crate) fn spend_warn(&mut self, id: &str) {
        let Some(index) = self.chats.session_position(id) else {
            return;
        };
        let near = self.spend_limits(index).find(|limit| {
            limit.spent < limit.allowed
                && limit.spent.saturating_mul(5) >= limit.allowed.saturating_mul(4)
        });
        let Some(near) = near else {
            return;
        };
        if self
            .chat
            .spend
            .warned
            .insert(format!("{}@{}", near.key, near.allowed))
        {
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "shake.spend.near",
                &[
                    ("spent", Arg::Str(&dollars(near.spent))),
                    ("limit", Arg::Str(&dollars(near.allowed))),
                ],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> (lumen_common::testutil::TestDir, State, usize) {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-spend", name);
        let mut state = State::new_with_data_dir(dir.join("data"));
        if state.chats.sessions.is_empty() {
            state.new_session();
        }
        let index = state.active_index();
        (dir, state, index)
    }

    fn pay(state: &mut State, index: usize, usd: f64) {
        let mut paid = Msg::assistant("done");
        paid.cost_usd = usd;
        state.chats.sessions[index].messages.push(paid);
        state.count_spend(1, usd);
    }

    #[test]
    fn a_chat_over_its_limit_waits_until_it_is_sent_again() {
        let (_dir, mut state, index) = state("pause");
        pay(&mut state, index, 1.25);
        assert!(!state.spend_hold(index), "off by default");

        state.set_session_spend_limit(100);
        let before = state.chats.sessions[index].messages.len();
        assert!(state.spend_hold(index));
        assert!(state.spend_hold(index));
        assert_eq!(
            state.chats.sessions[index].messages.len(),
            before + 1,
            "the reason is shown once"
        );
        state.spend_confirm(index);
        assert!(!state.spend_hold(index), "sending again continues");

        pay(&mut state, index, 1.0);
        assert!(state.spend_hold(index), "it pauses after another limit");
    }

    #[test]
    fn the_daily_limit_counts_every_chat_and_survives_a_restart() {
        let (dir, mut state, index) = state("daily");
        pay(&mut state, index, 0.6);
        state.new_session();
        let other = state.active_index();
        pay(&mut state, other, 0.6);
        state.set_daily_spend_limit(100);
        assert!(state.spend_hold(other));
        state.spend_confirm(other);
        assert!(!state.spend_hold(other));

        let mut again = State::new_with_data_dir(dir.join("data"));
        again.sync_day_spend(0.0);
        assert!((again.spent_today_usd() - 1.2).abs() < 1e-9);
    }

    #[test]
    fn a_spawned_runs_spend_counts_toward_the_day() {
        let (_dir, mut state, _) = state("agent");
        state.set_daily_spend_limit(100);
        let event = state.count_agent_spend(
            7,
            ChatEvent::Usage {
                input_tokens: 10,
                output_tokens: 5,
                cached_input_tokens: 0,
                cost_usd: 1.5,
            },
        );
        assert!(matches!(event, ChatEvent::Usage { .. }));
        assert!((state.spent_today_usd() - 1.5).abs() < 1e-9);
        assert!((state.total_cost() - 1.5).abs() < 1e-9);
        assert!(state.spend_hold(state.active_index()));
    }

    #[test]
    fn two_windows_add_to_one_tally_and_neither_overwrites_it() {
        let (dir, mut first, index) = state("windows");
        let mut second = State::new_with_data_dir(dir.join("data"));
        pay(&mut first, index, 0.6);
        second.count_spend(1, 0.6);
        first.count_spend(1, 0.1);
        assert!((first.spent_today_usd() - 1.3).abs() < 1e-9);
        second.set_daily_spend_limit(100);
        first.set_daily_spend_limit(100);
        assert!(first.spend_hold(index), "it sees the other window's spend");
    }

    #[test]
    fn continuing_from_the_pause_row_drops_it_and_allows_more() {
        let (_dir, mut state, index) = state("continue");
        state.set_session_spend_limit(100);
        pay(&mut state, index, 1.5);
        let before = state.chats.sessions[index].messages.len();
        assert!(state.spend_hold(index));
        let row = state.chats.sessions[index].messages.last().expect("row");
        assert!(State::is_spend_pause(row));
        assert_eq!(
            state.error_recoveries(row, true),
            [crate::ErrorAction::Continue],
        );
        // As after a restart, which forgets that the question was asked.
        state.chat.spend.asked = None;
        state.spend_continue();
        assert_eq!(state.chats.sessions[index].messages.len(), before);
        assert!(!state.spend_hold(index));
    }

    #[test]
    fn one_notice_comes_at_four_fifths_of_the_limit() {
        let (_dir, mut state, index) = state("near");
        state.set_session_spend_limit(100);
        let id = state.chats.sessions[index].id.clone();
        pay(&mut state, index, 0.5);
        state.status = StatusMessage::info("idle");
        state.spend_warn(&id);
        assert_eq!(&*state.status, "idle");
        pay(&mut state, index, 0.3);
        state.spend_warn(&id);
        assert!(state.status.contains("0.80"), "{}", &*state.status);
        state.status = StatusMessage::info("idle");
        state.spend_warn(&id);
        assert_eq!(&*state.status, "idle");
    }
}
