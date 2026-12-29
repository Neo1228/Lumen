//! The stable prefix of a model request (tool definitions, then system prompt) and why the
//! provider's prompt cache could not be reused for the next one.
//!
//! The causes follow the providers' own invalidation order, tools then system then messages.
//! The prefix is versioned and byte-stable, with a ledger of its resets, because cache writes
//! are a small share of prompt tokens but a large share of input spend.
//!
//! Only what this crate sends itself is watched: an agent CLI builds its own prompts.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::types::{ChatEvent, ChatRequest, Effort, Role};

/// Conversations whose last request is remembered; the longest idle go first.
const REMEMBERED: usize = 256;
/// Anthropic's default cache lifetime, counted from the start of the request that last used the
/// entry. No request here asks for the one-hour lifetime.
const CLAUDE_TTL: Duration = Duration::from_secs(5 * 60);
/// A heuristic for every other provider: they keep an entry longer than Anthropic's default or
/// do not say, and retention can differ by model. After an hour idle an entry is assumed gone.
const OTHER_TTL: Duration = Duration::from_secs(60 * 60);
/// Hex digits of a prefix version.
const VERSION_CHARS: usize = 16;

/// Why the cached prefix of a conversation's previous request does not serve this one. The first
/// cause that applies is reported, in the order of the variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheBreakCause {
    /// Nothing was sent before, so there is nothing to reuse.
    FirstRequest,
    /// Another provider or model.
    ModelChanged,
    /// The tool definitions, or their order.
    ToolsChanged,
    /// The system prompt.
    SystemChanged,
    /// The reasoning effort, which both Anthropic and OpenAI render into the prompt.
    ReasoningChanged,
    /// Earlier messages were changed or dropped (compaction, shake, trimming, an edit).
    HistoryRewritten,
    /// The conversation was idle past the cache lifetime.
    Expired,
}

impl CacheBreakCause {
    /// The name the evidence ledger writes.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FirstRequest => "first_request",
            Self::ModelChanged => "model",
            Self::ToolsChanged => "tools",
            Self::SystemChanged => "system",
            Self::ReasoningChanged => "reasoning",
            Self::HistoryRewritten => "history",
            Self::Expired => "expired",
        }
    }
}

thread_local! {
    static CONVERSATION: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Restores the previous conversation even when the turn unwinds.
struct Restore(String);

impl Drop for Restore {
    fn drop(&mut self) {
        let previous = std::mem::take(&mut self.0);
        CONVERSATION.with(|current| *current.borrow_mut() = previous);
    }
}

/// Run `send` as a turn of the conversation `id`, so that [`ChatEvent::CacheBreak`] compares it
/// with that conversation's previous turn even after its history was compacted. Without it, a
/// conversation is recognised by its folder and first prompt.
pub fn in_conversation<T>(id: &str, send: impl FnOnce() -> T) -> T {
    let _restore = Restore(CONVERSATION.with(|current| current.replace(id.to_owned())));
    send()
}

/// What the previous request of a conversation held.
struct Sent {
    turn: u64,
    model: String,
    tools: String,
    system: String,
    effort: Effort,
    /// The host's history, one digest per message.
    history: Vec<u64>,
    /// The messages as sent, one digest each.
    wire: Vec<u64>,
    at: Instant,
}

static SENT: Mutex<VecDeque<(String, Sent)>> = Mutex::new(VecDeque::new());

/// Watches the model requests of one turn.
pub(crate) struct PrefixWatch {
    conversation: String,
    turn: u64,
}

impl PrefixWatch {
    /// `None` for a side request: it neither reuses nor disturbs the conversation's cache.
    pub(crate) fn new(request: &ChatRequest) -> Option<Self> {
        static TURNS: AtomicU64 = AtomicU64::new(0);
        if request.side {
            return None;
        }
        let mut conversation = CONVERSATION.with(|current| current.borrow().clone());
        if conversation.is_empty() {
            let mut hasher = DefaultHasher::new();
            request.cwd.hash(&mut hasher);
            request
                .messages
                .iter()
                .find(|message| message.role == Role::User)
                .map(|message| &message.content)
                .hash(&mut hasher);
            conversation = format!("\0{:016x}", hasher.finish());
        }
        Some(Self {
            conversation,
            turn: TURNS.fetch_add(1, Ordering::Relaxed),
        })
    }

    /// Call once per model request, before it is sent, with the tool definitions and messages
    /// of its body.
    pub(crate) fn observe(
        &self,
        request: &ChatRequest,
        tools: &Value,
        wire: &[Value],
        emit: &mut dyn FnMut(ChatEvent),
    ) {
        if let Some((cause, prefix)) = self.compare(request, tools, wire, Instant::now()) {
            emit(ChatEvent::CacheBreak { cause, prefix });
        }
    }

    fn compare(
        &self,
        request: &ChatRequest,
        tools: &Value,
        wire: &[Value],
        at: Instant,
    ) -> Option<(CacheBreakCause, String)> {
        let now = Sent {
            turn: self.turn,
            model: format!("{}/{}", request.provider, request.model),
            tools: tools_hash(tools),
            system: lumen_common::hash::sha256_hex(request.system.as_bytes()),
            effort: request.effort,
            history: request
                .messages
                .iter()
                .map(|message| {
                    let mut hasher = DefaultHasher::new();
                    message.role.as_str().hash(&mut hasher);
                    message.content.hash(&mut hasher);
                    for image in &message.images {
                        image.data.hash(&mut hasher);
                    }
                    hasher.finish()
                })
                .collect(),
            wire: wire.iter().map(digest).collect(),
            at,
        };
        let mut sent = SENT.lock().unwrap_or_else(PoisonError::into_inner);
        let previous = sent
            .iter()
            .position(|(conversation, _)| *conversation == self.conversation)
            .and_then(|index| sent.remove(index))
            .map(|(_, previous)| previous);
        let cause = previous.map_or(Some(CacheBreakCause::FirstRequest), |previous| {
            cause(&previous, &now, &request.model)
        });
        let version = version(&now.tools, &now.system);
        if sent.len() >= REMEMBERED {
            sent.pop_front();
        }
        sent.push_back((self.conversation.clone(), now));
        cause.map(|cause| (cause, version))
    }
}

fn cause(previous: &Sent, now: &Sent, model: &str) -> Option<CacheBreakCause> {
    // Within a turn the request grows from the previous one. A new turn starts over from the
    // host's history, which leaves out the last turn's tool rounds: that is not a rewrite.
    let appended = if previous.turn == now.turn {
        now.wire.starts_with(&previous.wire)
    } else {
        now.history.starts_with(&previous.history)
    };
    let claude =
        now.model.starts_with("anthropic/") || model.to_ascii_lowercase().contains("claude");
    let ttl = if claude { CLAUDE_TTL } else { OTHER_TTL };
    if previous.model != now.model {
        Some(CacheBreakCause::ModelChanged)
    } else if previous.tools != now.tools {
        Some(CacheBreakCause::ToolsChanged)
    } else if previous.system != now.system {
        Some(CacheBreakCause::SystemChanged)
    } else if previous.effort != now.effort {
        Some(CacheBreakCause::ReasoningChanged)
    } else if !appended {
        Some(CacheBreakCause::HistoryRewritten)
    } else {
        (now.at.saturating_duration_since(previous.at) > ttl).then_some(CacheBreakCause::Expired)
    }
}

/// Hash of `value` without its `cache_control` marks, which move between requests without
/// changing what is cached.
fn digest(value: &Value) -> u64 {
    fn feed(value: &Value, hasher: &mut DefaultHasher) {
        std::mem::discriminant(value).hash(hasher);
        match value {
            Value::Null => {}
            Value::Bool(flag) => flag.hash(hasher),
            Value::Number(number) => number.to_string().hash(hasher),
            Value::String(text) => text.hash(hasher),
            Value::Array(items) => {
                items.len().hash(hasher);
                items.iter().for_each(|item| feed(item, hasher));
            }
            Value::Object(map) => {
                for (key, item) in map.iter().filter(|(key, _)| *key != "cache_control") {
                    key.hash(hasher);
                    feed(item, hasher);
                }
                // Closes the object, so nested and sibling keys hash apart.
                0xff_u8.hash(hasher);
            }
        }
    }
    let mut hasher = DefaultHasher::new();
    feed(value, &mut hasher);
    hasher.finish()
}

/// Hash of the tool definitions as they are serialised, order included.
fn tools_hash(tools: &Value) -> String {
    let mut tools = tools.clone();
    if let Some(items) = tools.as_array_mut() {
        for item in items.iter_mut().filter_map(Value::as_object_mut) {
            item.remove("cache_control");
        }
    }
    lumen_common::hash::sha256_hex(tools.to_string().as_bytes())
}

/// The version of a prefix: equal exactly when tools and system prompt are byte-identical.
fn version(tools: &str, system: &str) -> String {
    let mut version = lumen_common::hash::sha256_hex(format!("{tools}{system}").as_bytes());
    version.truncate(VERSION_CHARS);
    version
}

#[cfg(test)]
#[path = "prefix_tests.rs"]
mod tests;
