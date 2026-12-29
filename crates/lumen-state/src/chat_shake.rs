//! The shake policy: what of the history to leave out of requests, and when that pays.
//!
//! A shake only sets [`ShakeMark`]s ([`lumen_core::shake`]); the transcript keeps everything.
//! Leaving something out changes the request from that message on, so the provider has to read
//! the rest of the history again instead of taking it from its cache. The automatic policy
//! therefore acts only when the history is close to the budget, when the cache is cold anyway,
//! or when the saving repays the re-read over the requests still to come.

use std::collections::BTreeSet;

use lumen_core::shake::{self, ShakeMark};
use lumen_core::timeutil::now_secs;

use crate::State;
use crate::chat_context::{
    applies_shake, estimate_tokens_for_model, live_start, replay_content, replayed_images,
    tool_activity_block,
};
use crate::model::{Msg, RoleKind};
use crate::status::StatusMessage;

/// In the data folder: the chats [`State::shake_held`] names.
const HELD_FILE: &str = "shake-held.json";
/// Turns the automatic policy never touches, counted by their prompts.
const AUTO_KEPT_TURNS: usize = 4;
/// Rendered tool blocks longer than this many characters are eligible.
const AUTO_TOOL_CHARS: usize = 600;
const MANUAL_TOOL_CHARS: usize = 300;
/// Fenced and XML blocks of at least this many bytes are eligible.
const AUTO_BLOCK_BYTES: u32 = 4_000;
const MANUAL_BLOCK_BYTES: u32 = 1_000;
/// What one attached image counts as.
const IMAGE_TOKENS: usize = 1_024;
/// Share of the history budget past which shaking is worth a cache miss, in percent.
const PRESSURE_PERCENT: usize = 70;
/// Smallest saving worth acting on under pressure or with a cold cache.
const MIN_SAVING_TOKENS: usize = 2_000;
/// Smallest saving worth breaking a warm cache for.
const MIN_WARM_SAVING_TOKENS: usize = 8_000;
/// Requests assumed still to come in a chat, over which a saving repays.
const REQUESTS_AHEAD: f64 = 10.0;

/// How shaking is set up, from `LUMEN_SHAKE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShakeMode {
    /// The policy runs before each turn, and `/shake` works.
    Auto,
    /// Only `/shake`.
    Manual,
    Off,
}

impl ShakeMode {
    pub(crate) fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("off") => Self::Off,
            Some(value) if value.eq_ignore_ascii_case("manual") => Self::Manual,
            _ => Self::Auto,
        }
    }

    pub(crate) fn current() -> Self {
        Self::parse(
            lumen_common::proc::login_env::var("LUMEN_SHAKE")
                .ok()
                .as_deref(),
        )
    }
}

/// The kinds of content a shake may cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Classes {
    pub(crate) tools: bool,
    pub(crate) images: bool,
    pub(crate) blocks: bool,
}

impl Classes {
    pub(crate) const ALL: Self = Self {
        tools: true,
        images: true,
        blocks: true,
    };

    fn named(name: &str) -> Option<Self> {
        let none = Self {
            tools: false,
            images: false,
            blocks: false,
        };
        match name {
            "" => Some(Self::ALL),
            "tools" => Some(Self {
                tools: true,
                ..none
            }),
            "images" => Some(Self {
                images: true,
                ..none
            }),
            "blocks" => Some(Self {
                blocks: true,
                ..none
            }),
            _ => None,
        }
    }
}

/// The marks a shake would set, and what they would save.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShakePlan {
    /// `(message index, its new mark)`, oldest first.
    pub(crate) marks: Vec<(usize, ShakeMark)>,
    pub(crate) tools: usize,
    pub(crate) blocks: usize,
    pub(crate) images: usize,
    /// Estimated tokens saved on every later request.
    pub(crate) saved: usize,
}

impl ShakePlan {
    pub(crate) fn apply(&self, messages: &mut [Msg]) {
        for (index, mark) in &self.marks {
            if let Some(msg) = messages.get_mut(*index) {
                msg.shake = *mark;
            }
        }
    }
}

fn cost(msg: &Msg, estimate: &dyn Fn(&str) -> usize) -> usize {
    estimate(&replay_content(msg, true))
        .saturating_add(replayed_images(msg, true).saturating_mul(IMAGE_TOKENS))
}

fn cut_blocks(msg: &Msg, min_bytes: u32) -> usize {
    if min_bytes == 0 {
        return 0;
    }
    let text = msg.attached.as_deref().unwrap_or(&msg.text);
    shake::shake_blocks(text, min_bytes as usize, &lumen_provider::spill::id_of)
        .1
        .len()
}

/// Where the rows a shake leaves alone begin: the prompt `kept` turns from the end.
fn protected_from(messages: &[Msg], kept: usize) -> usize {
    messages
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, msg)| msg.role == RoleKind::User)
        .nth(kept - 1)
        .map_or(0, |(index, _)| index)
}

/// Whether the newest prompt got an error instead of a reply: it is history that no later turn
/// is answering, and an oversized one is what a manual shake is for.
fn last_prompt_failed(messages: &[Msg]) -> bool {
    let prompt = protected_from(messages, 1);
    messages
        .iter()
        .skip(prompt + 1)
        .find(|msg| msg.role != RoleKind::System)
        .is_some_and(|reply| reply.error)
}

/// What a shake of `classes` would cut from `messages`. A manual one reaches further: all but the
/// last exchange (that too when it failed), and smaller pieces.
pub(crate) fn plan(
    messages: &[Msg],
    manual: bool,
    classes: Classes,
    estimate: &dyn Fn(&str) -> usize,
) -> ShakePlan {
    let (kept, tool_chars, block_bytes) = if manual {
        (1, MANUAL_TOOL_CHARS, MANUAL_BLOCK_BYTES)
    } else {
        (AUTO_KEPT_TURNS, AUTO_TOOL_CHARS, AUTO_BLOCK_BYTES)
    };
    let mut plan = ShakePlan::default();
    let end = if manual && last_prompt_failed(messages) {
        messages.len()
    } else {
        protected_from(messages, kept)
    };
    for (index, msg) in messages
        .iter()
        .enumerate()
        .take(end)
        .skip(live_start(messages))
    {
        if msg.error || msg.role == RoleKind::System {
            continue;
        }
        let mut add = ShakeMark::default();
        if classes.tools && !msg.shake.tools && !msg.tools.is_empty() {
            add.tools = tool_activity_block(&msg.tools).chars().count() > tool_chars;
        }
        if classes.images && !msg.shake.images && msg.role == RoleKind::User {
            add.images = !msg.images.is_empty();
        }
        if classes.blocks && cut_blocks(msg, block_bytes) > cut_blocks(msg, msg.shake.blocks_over) {
            add.blocks_over = block_bytes;
        }
        if add.is_none() {
            continue;
        }
        let mut shaken = msg.clone();
        shaken.shake = msg.shake.union(add);
        let saved = cost(msg, estimate).saturating_sub(cost(&shaken, estimate));
        if saved == 0 {
            continue;
        }
        plan.saved = plan.saved.saturating_add(saved);
        plan.tools += usize::from(add.tools);
        plan.images += if add.images { msg.images.len() } else { 0 };
        if add.blocks_over > 0 {
            plan.blocks += cut_blocks(&shaken, shaken.shake.blocks_over)
                .saturating_sub(cut_blocks(msg, msg.shake.blocks_over));
        }
        plan.marks.push((index, shaken.shake));
    }
    plan
}

/// What the automatic policy weighs a plan by. Token figures are estimates.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Economics {
    pub(crate) saved: usize,
    pub(crate) history: usize,
    pub(crate) budget: usize,
    /// Tokens between the first cut and the last turn, which the next request would otherwise
    /// have taken from the cache. The last turn is rebuilt anyway.
    pub(crate) suffix: usize,
    /// The cache cannot help the next request anyway.
    pub(crate) cold: bool,
    /// Price of a cached read and of a fresh write, as shares of the input price.
    pub(crate) read: f64,
    pub(crate) write: f64,
}

impl Economics {
    pub(crate) fn pays(&self) -> bool {
        if self.saved < MIN_SAVING_TOKENS {
            return false;
        }
        if self.cold || self.history > self.budget / 100 * PRESSURE_PERCENT {
            return true;
        }
        let reread = self.suffix.saturating_sub(self.saved);
        self.saved >= MIN_WARM_SAVING_TOKENS
            && self.read * self.saved as f64 * REQUESTS_AHEAD
                > (self.write - self.read) * reread as f64
    }
}

/// What a provider's prompt cache does with an unused and with a rewritten prompt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CacheTerms {
    /// Idle seconds after which the cache is taken to be gone.
    pub(crate) ttl_secs: u64,
    /// Price of a cached read and of a fresh write, as shares of the input price.
    pub(crate) read: f64,
    pub(crate) write: f64,
}

/// The terms of `(provider, model)`: the prices from the model table, and the longest documented
/// lifetime, so that a warm cache is not taken for a cold one. An unpriced model is assumed to
/// read at 0.05 of the input price, the low end, so keeping its cache is not undervalued.
///
/// Lifetimes (read 2026-12-28): Anthropic keeps a default entry 5 minutes
/// (<https://platform.claude.com/docs/en/about-claude/pricing>); OpenAI keeps a GPT-5.6+ prefix
/// at least 30 minutes and earlier ones up to an hour
/// (<https://developers.openai.com/api/docs/guides/prompt-caching>); Gemini keeps one up to 24
/// hours (<https://aistudio.google.com/docs/caching>) and DeepSeek hours to days
/// (<https://api-docs.deepseek.com/guides/kv_cache>).
pub(crate) fn cache_terms(provider: &str, model: &str) -> CacheTerms {
    let ttl_secs = match provider {
        "anthropic" => 300,
        "openai" => 3_600,
        _ => 24 * 3_600,
    };
    let pricing = lumen_provider::model_info(provider, model).pricing;
    let share = |price: f64, unknown: f64| {
        if price > 0.0 && pricing.input_per_mtok > 0.0 {
            price / pricing.input_per_mtok
        } else {
            unknown
        }
    };
    CacheTerms {
        ttl_secs,
        read: share(pricing.cached_input_per_mtok, 0.05),
        write: share(pricing.cache_write_per_mtok, 1.0),
    }
}

/// Seconds since the last reply ended, when the transcript says when that was.
fn idle_secs(messages: &[Msg], now: u64) -> Option<u64> {
    let last = messages
        .iter()
        .rev()
        .find(|msg| msg.role == RoleKind::Assistant && msg.timestamp > 0)?;
    let ended = last.timestamp + u64::from(last.worked_secs.unwrap_or(0));
    Some(now.saturating_sub(ended))
}

/// `(tokens saved, messages)` of the marks in force for `provider`.
pub(crate) fn shaken_totals(messages: &[Msg], provider: &str, model: &str) -> (usize, usize) {
    if !applies_shake(provider) {
        return (0, 0);
    }
    let estimate = |text: &str| lumen_provider::estimate_tokens(provider, model, text);
    messages
        .iter()
        .skip(live_start(messages))
        .filter(|msg| !msg.error && !msg.shake.is_none())
        .fold((0, 0), |(tokens, count), msg| {
            let mut whole = msg.clone();
            whole.shake = ShakeMark::default();
            let saved = cost(&whole, &estimate).saturating_sub(cost(msg, &estimate));
            (tokens + saved, count + 1)
        })
}

impl State {
    /// Run the automatic policy before a turn of `session_index` is built. Returns the tokens
    /// saved when it cut something.
    pub(crate) fn auto_shake(
        &mut self,
        session_index: usize,
        history_budget: usize,
        provider: &str,
        model: &str,
        mode: ShakeMode,
    ) -> Option<usize> {
        let session = self.sessions.get(session_index)?;
        let sent_to = (provider.to_owned(), model.to_owned(), self.effort);
        let previous = self
            .context
            .sent_to
            .insert(session.id.clone(), sent_to.clone());
        if mode != ShakeMode::Auto || !applies_shake(provider) {
            return None;
        }
        let estimate = |text: &str| estimate_tokens_for_model(provider, model, text);
        let messages = &session.messages;
        let plan = plan(messages, false, Classes::ALL, &estimate);
        let first = plan.marks.first()?.0;
        // `/shake undo` holds until the user shakes again.
        if self.shake_held().contains(&session.id) {
            return None;
        }
        let history = crate::chat_context::estimate_messages_for_model(messages, provider, model);
        let last_turn = protected_from(messages, 1);
        let suffix = messages
            .get(first..last_turn)
            .unwrap_or_default()
            .iter()
            .filter(|msg| !msg.error)
            .map(|msg| cost(msg, &estimate))
            .sum();
        let changed_settings = previous.is_some_and(|previous| previous != sent_to);
        let terms = cache_terms(provider, model);
        let expired = idle_secs(messages, now_secs()).is_some_and(|idle| idle > terms.ttl_secs);
        let economics = Economics {
            saved: plan.saved,
            history,
            budget: history_budget,
            suffix,
            cold: changed_settings || expired,
            read: terms.read,
            write: terms.write,
        };
        if !economics.pays() {
            return None;
        }
        plan.apply(&mut self.sessions.get_mut(session_index)?.messages);
        self.context.invalidate();
        Some(plan.saved)
    }

    /// `/shake [tools|images|blocks|preview|undo]`.
    pub(crate) fn shake_command(&mut self, rest: &str, mode: ShakeMode) {
        let argument = rest.trim().to_ascii_lowercase();
        let classes = Classes::named(&argument);
        if classes.is_none() && !matches!(argument.as_str(), "preview" | "undo") {
            self.status = StatusMessage::info(crate::i18n::tr("shake.usage"));
            return;
        }
        if self.turn_is_here() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.busy_stop_or_wait_first"));
            return;
        }
        if self.context.compacting {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.compaction_already_running"));
            return;
        }
        // Undo works everywhere: it only clears marks.
        if argument == "undo" {
            self.undo_shake();
            return;
        }
        if mode == ShakeMode::Off {
            self.status = StatusMessage::info(crate::i18n::tr("shake.disabled"));
            return;
        }
        if !applies_shake(&self.provider) {
            self.status = StatusMessage::info(crate::i18n::tr("shake.cannot_trim"));
            return;
        }
        let (provider, model) = (self.provider.clone(), self.model.clone());
        let estimate = |text: &str| estimate_tokens_for_model(&provider, &model, text);
        let plan = self
            .active_session()
            .map_or_else(ShakePlan::default, |session| {
                plan(
                    &session.messages,
                    true,
                    classes.unwrap_or(Classes::ALL),
                    &estimate,
                )
            });
        if argument != "preview" {
            // Shaking again ends what an earlier undo asked for.
            self.set_shake_held(&self.active_session_id(), false);
        }
        if plan.marks.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("shake.nothing"));
            return;
        }
        let tokens = crate::context_info::format_context_tokens(plan.saved);
        let counts = [
            ("tools", crate::i18n::Arg::Usize(plan.tools)),
            ("blocks", crate::i18n::Arg::Usize(plan.blocks)),
            ("images", crate::i18n::Arg::Usize(plan.images)),
            ("tokens", crate::i18n::Arg::Str(&tokens)),
        ];
        if argument == "preview" {
            self.status = StatusMessage::info(crate::i18n::tr_args("shake.preview", &counts));
            return;
        }
        if let Some(session) = self.active_session_mut() {
            plan.apply(&mut session.messages);
            session.updated = now_secs();
        }
        self.context.invalidate();
        self.status = StatusMessage::success(crate::i18n::tr_args("shake.status", &counts));
        self.save();
    }

    /// Clear every mark of the chat on screen: requests are what they were before, and the
    /// automatic policy leaves them so.
    fn undo_shake(&mut self) {
        let mut restored = 0usize;
        if let Some(session) = self.active_session_mut() {
            for msg in &mut session.messages {
                if !msg.shake.is_none() {
                    msg.shake = ShakeMark::default();
                    restored += 1;
                }
            }
            if restored > 0 {
                session.updated = now_secs();
            }
        }
        self.context.invalidate();
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "shake.restored",
            &[("messages", crate::i18n::Arg::Usize(restored))],
        ));
        if restored > 0 {
            self.set_shake_held(&self.active_session_id(), true);
            self.save();
        }
    }

    /// Chats whose shake the user took back: the automatic policy leaves them alone. Kept beside
    /// the store rather than in the marks, so undo gives the transcript back byte for byte.
    pub(crate) fn shake_held(&self) -> BTreeSet<String> {
        std::fs::read(self.data_dir.join(HELD_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub(crate) fn set_shake_held(&self, session_id: &str, held: bool) {
        let mut chats = self.shake_held();
        let changed = if held {
            chats.insert(session_id.to_owned())
        } else {
            chats.remove(session_id)
        };
        if changed && let Ok(json) = serde_json::to_vec(&chats) {
            // Losing it costs one more automatic shake, which `/shake undo` takes back again.
            let _ = lumen_core::fsutil::write_private(&self.data_dir.join(HELD_FILE), json);
        }
    }
}

#[cfg(test)]
#[path = "tests/shake.rs"]
mod tests;
