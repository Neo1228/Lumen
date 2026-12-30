//! What the one agent loop needs from a provider: build a request from its transcript, send it,
//! and write the reply and its tool results back in the provider's shape. Everything else (tools,
//! gates, subagents, retries, stop reasons, budget) is the loop's.

use std::path::Path;

use serde_json::Value;

use crate::types::{ChatEvent, ChatRequest, ProviderError};
use crate::wire::Stop;

/// One tool call of the model, with its arguments as sent.
#[derive(Debug)]
pub(crate) struct PendingCall {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) args_string: String,
    pub(crate) args_value: Value,
}

impl PendingCall {
    /// A call whose arguments arrived as a JSON value.
    pub(crate) fn new(id: String, name: String, args: Value) -> Self {
        Self {
            id,
            name,
            args_string: args.to_string(),
            args_value: args,
        }
    }
}

/// The answer to one call, before the provider's shape.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) text: String,
    /// `(mime type, base64 data)` of a screenshot.
    pub(crate) image: Option<(String, String)>,
}

/// What one response billed.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Used {
    pub(crate) input: u64,
    pub(crate) output: u64,
    pub(crate) cached: u64,
    /// Prompt tokens written to the provider cache (included in `input`).
    pub(crate) cache_write: u64,
    /// Zero leaves the price to the registry.
    pub(crate) cost: f64,
    /// Searches the provider ran and bills on top of the tokens.
    pub(crate) searches: u64,
    /// `cost` is the table price the registry would apply itself: it is reported only once a
    /// response wrote the cache, so that all of a request's steps are priced the same way.
    pub(crate) registry_priced: bool,
}

/// USD the provider bills for one web search: Anthropic and `OpenAI` both list 10 per 1,000.
const SEARCH_USD: f64 = 0.01;

impl Used {
    /// The price of the searches.
    pub(crate) fn search_fees(self) -> f64 {
        self.searches as f64 * SEARCH_USD
    }

    /// Whether this response has a price the registry cannot work out from the tokens.
    pub(crate) fn own_price(self) -> bool {
        self.cache_write > 0 || self.searches > 0
    }
}

/// One whole response.
#[derive(Debug)]
pub(crate) struct Reply {
    pub(crate) text: String,
    pub(crate) calls: Vec<PendingCall>,
    pub(crate) stop: Stop,
    /// `None` when the wire reported its usage itself.
    pub(crate) used: Option<Used>,
    /// The assistant message, in the wire's shape.
    pub(crate) echo: Value,
}

/// One provider's transcript and transport for one request.
///
/// `send` reports `Delta`, `Thought` and `ResponseHeaders` as they arrive; the loop sees them.
pub(crate) trait Wire {
    /// Whether the model is offered tools. A wire without them answers in one reply.
    fn agentic(&self) -> bool {
        true
    }

    /// The provider whose context window bounds the transcript.
    fn limits_provider(&self) -> &'static str;

    /// The messages so far, in the wire's shape.
    fn history(&mut self) -> &mut Vec<Value>;

    /// Characters of the request that are neither history nor tools.
    fn fixed_chars(&self) -> usize {
        0
    }

    /// Earlier messages were cut to save room.
    fn rewritten(&mut self) {}

    /// Ready the next request, with OpenAI-shaped function definitions (none: offer no tools).
    fn prepare(&mut self, tools: Vec<Value>);

    /// The tools and messages the prepared request starts with, for the cache watch.
    fn prefix(&self) -> Option<(&Value, &[Value])>;

    fn send(
        &mut self,
        turn: usize,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<Reply, ProviderError>;

    /// The error to report for a failed send.
    fn explain(&self, error: ProviderError) -> ProviderError {
        error
    }

    /// Whether a first request that showed nothing is left to the caller's key and base rotation.
    fn rotates(&self) -> bool {
        false
    }

    /// Send back the text of an answer that was cut, and ask for the rest.
    fn push_cut(&mut self, text: &str);

    /// A stop check sends the model back with `feedback`.
    fn push_feedback(&mut self, reply: Reply, feedback: String);

    /// Drop the calls of a reply that must not run them.
    fn drop_calls(&self, reply: &mut Reply) {
        reply.calls.clear();
    }

    /// Append the assistant message whose calls run next.
    fn push_calls(&mut self, reply: &Reply);

    fn push_results(&mut self, answers: Vec<Answer>);

    /// The round starting at `start` is recorded: the wire may now shrink it.
    fn after_round(&mut self, start: usize);

    /// The row id of a main agent's call that is not a `task`.
    fn row_id(&self, _turn: usize, _call: &PendingCall) -> String {
        String::new()
    }
}

/// How a request reaches its model; cloned into each subagent's thread.
#[derive(Clone)]
pub(crate) struct Transport {
    pub(crate) agent: ureq::Agent,
    pub(crate) base: String,
    pub(crate) key: String,
    pub(crate) open: Open,
}

/// Builds a wire for one request. `root` is the resolved working directory.
pub(crate) type Open = for<'a> fn(Transport, &'a ChatRequest, &Path) -> Box<dyn Wire + 'a>;
