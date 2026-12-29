//! What a chat spent and why: the five usage numbers of a turn or a chat, and the requests that
//! could not reuse the provider's prompt cache.

use lumen_core::session::{CacheBreakNote, Msg, UsageDetail};
use lumen_provider::{CacheBreakCause, Purpose};

use crate::State;

/// Prices older than this are flagged as possibly out of date.
const PRICES_STALE_DAYS: u64 = 90;

/// The five numbers of a turn or a chat, and what they cost.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UsageParts {
    /// Prompt tokens neither read from nor written to the cache.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    /// Side requests and compaction summaries.
    pub aux_calls: u32,
    pub cost_usd: f64,
}

impl UsageParts {
    /// `None` for a message that recorded no breakdown (a prompt, or an earlier build's reply).
    #[must_use]
    pub fn of(msg: &Msg) -> Option<Self> {
        let detail = msg.usage_detail.as_deref()?;
        if msg.tokens == 0 {
            return None;
        }
        let prompt = msg.tokens.saturating_sub(detail.output_tokens);
        Some(Self {
            input: prompt
                .saturating_sub(msg.cached_tokens)
                .saturating_sub(msg.cache_write_tokens),
            cache_read: msg.cached_tokens,
            cache_write: msg.cache_write_tokens,
            output: detail.output_tokens,
            aux_calls: detail.aux_calls,
            cost_usd: msg.cost_usd,
        })
    }

    fn add(&mut self, other: Self) {
        self.input = self.input.saturating_add(other.input);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
        self.output = self.output.saturating_add(other.output);
        self.aux_calls = self.aux_calls.saturating_add(other.aux_calls);
        self.cost_usd += other.cost_usd;
    }

    #[must_use]
    pub fn total(self) -> u64 {
        self.input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
            .saturating_add(self.output)
    }

    /// Share of the prompt served from the cache, in percent.
    #[must_use]
    pub fn reused_percent(self) -> u64 {
        let prompt = self.total().saturating_sub(self.output);
        (self.cache_read.saturating_mul(100))
            .checked_div(prompt)
            .unwrap_or(0)
    }
}

/// Requests that missed the cache for one cause.
#[derive(Clone, Debug, PartialEq)]
pub struct BreakTotal {
    /// The provider's name for the cause, see `CacheBreakCause::as_str`.
    pub cause: String,
    pub count: u32,
    /// Estimated price of writing the prompt again instead of reading it; 0 when unknown.
    pub extra_usd: f64,
}

impl BreakTotal {
    /// The cause is something that can be kept unchanged, unlike an idle cache that expired.
    #[must_use]
    pub fn avoidable(&self) -> bool {
        self.cause != CacheBreakCause::Expired.as_str()
    }
}

/// Usage of some messages: the five numbers and the cache misses, costliest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UsageSummary {
    pub parts: UsageParts,
    /// Tokens of replies saved without a breakdown, which `parts` leaves out.
    pub unsplit_tokens: u64,
    /// What all the messages cost, with or without a breakdown.
    pub cost_usd: f64,
    pub breaks: Vec<BreakTotal>,
}

impl UsageSummary {
    pub(crate) fn of<'a>(messages: impl Iterator<Item = &'a Msg>) -> Self {
        let mut summary = Self::default();
        summary.add_messages(messages);
        summary.sort();
        summary
    }

    fn add_messages<'a>(&mut self, messages: impl Iterator<Item = &'a Msg>) {
        for msg in messages {
            self.cost_usd += msg.cost_usd;
            match UsageParts::of(msg) {
                Some(parts) => self.parts.add(parts),
                None => self.unsplit_tokens = self.unsplit_tokens.saturating_add(msg.tokens),
            }
            for note in msg
                .usage_detail
                .iter()
                .flat_map(|detail| &detail.cache_breaks)
            {
                self.add_miss(&note.cause, 1, note.extra_usd);
            }
        }
    }

    fn add_miss(&mut self, cause: &str, count: u32, extra_usd: f64) {
        match self.breaks.iter_mut().find(|total| total.cause == cause) {
            Some(total) => {
                total.count += count;
                total.extra_usd += extra_usd;
            }
            None => self.breaks.push(BreakTotal {
                cause: cause.to_owned(),
                count,
                extra_usd,
            }),
        }
    }

    fn merge(&mut self, other: &Self) {
        self.parts.add(other.parts);
        self.unsplit_tokens = self.unsplit_tokens.saturating_add(other.unsplit_tokens);
        self.cost_usd += other.cost_usd;
        for miss in &other.breaks {
            self.add_miss(&miss.cause, miss.count, miss.extra_usd);
        }
    }

    /// Costliest first.
    fn sort(&mut self) {
        self.breaks.sort_by(|a, b| {
            b.extra_usd
                .total_cmp(&a.extra_usd)
                .then(b.count.cmp(&a.count))
        });
    }
}

impl State {
    /// Usage of the chat on screen.
    #[must_use]
    pub fn chat_usage(&self) -> UsageSummary {
        self.usage_of_sessions(self.chats.active_session())
    }

    /// Usage of every chat held here.
    #[must_use]
    pub fn all_chats_usage(&self) -> UsageSummary {
        self.usage_of_sessions(&self.chats.sessions)
    }

    /// What `sessions` used, the transcripts that left memory included.
    fn usage_of_sessions<'a>(
        &self,
        sessions: impl IntoIterator<Item = &'a lumen_core::session::Session>,
    ) -> UsageSummary {
        let mut summary = UsageSummary::default();
        for session in sessions {
            summary.add_messages(session.messages.iter());
            if let Some(cold) = self.cold_usage(&session.id) {
                summary.merge(&cold);
            }
        }
        summary.sort();
        summary
    }

    /// The day the built-in price table was checked, and whether that is long ago.
    #[must_use]
    pub fn price_table_date(&self) -> (&'static str, bool) {
        let checked = lumen_provider::PRICES_CHECKED;
        let cutoff = lumen_core::timeutil::now_secs().saturating_sub(PRICES_STALE_DAYS * 86_400);
        (checked, crate::stats::day_key(cutoff).as_str() > checked)
    }

    /// A request of the reply at `slot` cannot reuse the chat's cache.
    pub(crate) fn note_cache_break(
        &mut self,
        id: &str,
        slot: Option<(usize, usize)>,
        cause: CacheBreakCause,
        prefix: &str,
    ) {
        let model = self
            .chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .map(|run| run.model.clone())
            .unwrap_or_default();
        self.evidence_cache_break(id, cause, prefix, &model);
        // The first request of a chat has nothing to reuse: not a miss.
        if cause == CacheBreakCause::FirstRequest {
            return;
        }
        if let Some(msg) = self.msg_at(slot) {
            msg.usage_detail
                .get_or_insert_default()
                .cache_breaks
                .push(CacheBreakNote {
                    cause: cause.as_str().to_owned(),
                    ..CacheBreakNote::default()
                });
            self.chat.spend.open_break = Some(id.to_owned());
        }
    }

    /// `tokens` of the next usage report were written to the cache: price the open miss.
    pub(crate) fn note_cache_write(&mut self, id: &str, slot: Option<(usize, usize)>, tokens: u64) {
        self.chat.spend.pending_write = Some((id.to_owned(), tokens));
        let open = self.chat.spend.open_break.take_if(|open| open == id);
        let premium = self
            .chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .and_then(|run| self.models.providers.find(&run.provider, &run.model))
            .map(|spec| {
                let pricing = spec.model_info().pricing;
                let write = if pricing.cache_write_per_mtok > 0.0 {
                    pricing.cache_write_per_mtok
                } else {
                    pricing.input_per_mtok
                };
                (write - pricing.cached_input_per_mtok).max(0.0)
            });
        if let Some(msg) = self.msg_at(slot) {
            msg.cache_write_tokens = msg.cache_write_tokens.saturating_add(tokens);
            if open.is_some()
                && let Some(note) = msg
                    .usage_detail
                    .as_deref_mut()
                    .and_then(|detail| detail.cache_breaks.last_mut())
            {
                note.write_tokens = tokens;
                #[expect(clippy::cast_precision_loss, reason = "a token count, as an estimate")]
                let millions = tokens as f64 / 1_000_000.0;
                note.extra_usd = millions * premium.unwrap_or(0.0);
            }
        }
    }

    /// The cache writes announced for the usage report of chat `id` that is being applied.
    pub(crate) fn take_cache_write(&mut self, id: &str) -> u64 {
        self.chat
            .spend
            .pending_write
            .take_if(|(chat, _)| chat == id)
            .map_or(0, |(_, tokens)| tokens)
    }
}

/// Add one usage report's output and, for an auxiliary call, the call itself to `msg`.
pub(crate) fn add_detail(msg: &mut Msg, output_tokens: u64, purpose: Option<Purpose>) {
    let detail = msg
        .usage_detail
        .get_or_insert_with(Box::<UsageDetail>::default);
    detail.output_tokens = detail.output_tokens.saturating_add(output_tokens);
    if purpose.is_some_and(Purpose::is_auxiliary) {
        detail.aux_calls = detail.aux_calls.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(tokens: u64, cached: u64, written: u64, output: u64) -> Msg {
        let mut msg = Msg::assistant("done");
        msg.tokens = tokens;
        msg.cached_tokens = cached;
        msg.cache_write_tokens = written;
        add_detail(&mut msg, output, Some(Purpose::Compaction));
        msg
    }

    #[test]
    fn the_five_numbers_split_the_prompt_without_counting_twice() {
        let mut msg = reply(1_000, 600, 100, 200);
        add_detail(&mut msg, 0, Some(Purpose::Explore));
        let parts = UsageParts::of(&msg).expect("recorded");
        assert_eq!(
            (
                parts.input,
                parts.cache_read,
                parts.cache_write,
                parts.output
            ),
            (100, 600, 100, 200)
        );
        assert_eq!(parts.aux_calls, 1);
        assert_eq!(parts.total(), 1_000);
        assert_eq!(parts.reused_percent(), 75);
        assert!(UsageParts::of(&Msg::assistant("old")).is_none());
    }

    #[test]
    fn a_miss_keeps_its_cache_writes_and_the_first_request_is_none() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-cost", "miss");
        let mut state = State::new_with_data_dir(dir.join("data"));
        if state.chats.sessions.is_empty() {
            state.new_session();
        }
        let index = state.active_index();
        state.chats.sessions[index]
            .messages
            .push(Msg::assistant("done"));
        let at = state.chats.sessions[index].messages.len() - 1;
        let slot = Some((index, at));
        let id = state.chats.sessions[index].id.clone();

        state.note_cache_break(&id, slot, CacheBreakCause::FirstRequest, "p0");
        state.note_cache_write(&id, slot, 50);
        assert_eq!(state.take_cache_write(&id), 50);
        assert!(state.chat_usage().breaks.is_empty());

        state.note_cache_break(&id, slot, CacheBreakCause::HistoryRewritten, "p1");
        state.note_cache_write(&id, slot, 700);
        state.note_cache_write(&id, slot, 9);
        let msg = &state.chats.sessions[index].messages[at];
        let notes = &msg.usage_detail.as_deref().expect("detail").cache_breaks;
        assert_eq!(notes.len(), 1);
        assert_eq!(
            (notes[0].cause.as_str(), notes[0].write_tokens),
            ("history", 700)
        );
        assert_eq!(msg.cache_write_tokens, 759);
    }

    #[test]
    fn cache_misses_are_counted_by_cause_costliest_first() {
        let mut msg = reply(10, 0, 0, 1);
        for (cause, extra) in [("expired", 0.0), ("model", 0.2), ("expired", 0.0)] {
            msg.usage_detail
                .get_or_insert_default()
                .cache_breaks
                .push(CacheBreakNote {
                    cause: cause.to_owned(),
                    write_tokens: 0,
                    extra_usd: extra,
                });
        }
        let mut old = Msg::assistant("old");
        old.tokens = 40;
        let summary = UsageSummary::of([&msg, &old].into_iter());
        assert_eq!(summary.unsplit_tokens, 40);
        assert_eq!(summary.breaks[0].cause, "model");
        assert!(summary.breaks[0].avoidable());
        assert_eq!(summary.breaks[1].count, 2);
        assert!(!summary.breaks[1].avoidable());
    }
}
