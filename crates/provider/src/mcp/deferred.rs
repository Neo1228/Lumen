//! Loading MCP tool definitions on demand.
//!
//! Every definition is sent with every request, so many MCP tools cost many tokens before the model
//! does anything. Above [`DEFER_ABOVE_TOKENS`] only [`TOOL_SEARCH`] is sent, with the names of the
//! tools; the model asks for the ones it needs and their definitions follow from the next request on.
//!
//! The provider's prompt cache matches the request from its start, and the tool list is near the
//! start. So the order is fixed: built-in tools, `tool_search`, then loaded tools in the order they
//! were loaded. Loaded tools stay loaded for the conversation. The cached prefix breaks only when
//! the list really changes: a tool is loaded (once per tool), a server changes its tools, a tool is
//! switched off, or the setting is changed.

use crate::model_table::ModelFamily;
use crate::tokens::estimate_for_family;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

/// Name of the tool that loads MCP tools.
pub(crate) const TOOL_SEARCH: &str = "tool_search";
/// MCP definitions estimated above this many tokens are loaded on demand.
pub(super) const DEFER_ABOVE_TOKENS: usize = 8_000;
/// Longest list of tool names inside the `tool_search` description, in characters.
const CATALOG_CHARS: usize = 4_000;
const DEFAULT_MATCHES: usize = 5;
const MAX_MATCHES: usize = 10;
/// Conversations whose loaded tools are remembered between turns.
const REMEMBERED: usize = 64;

static DEFER: AtomicBool = AtomicBool::new(true);

/// Turn on-demand loading of MCP tools on (the default) or off.
pub fn set_deferred_mcp_tools(on: bool) {
    DEFER.store(on, Ordering::Relaxed);
}

#[cfg(test)]
thread_local! {
    /// Lets a test send every definition on its own thread.
    pub(crate) static TEST_DEFER_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn enabled() -> bool {
    #[cfg(test)]
    if TEST_DEFER_OFF.with(std::cell::Cell::get) {
        return false;
    }
    DEFER.load(Ordering::Relaxed)
}

/// Estimated tokens `definitions` add to a request.
pub(super) fn tokens(definitions: &[Value]) -> usize {
    definitions
        .iter()
        .map(|def| estimate_for_family(ModelFamily::Generic, &def.to_string()))
        .sum()
}

pub(super) fn should_defer(definitions: &[Value]) -> bool {
    enabled() && tokens(definitions) > DEFER_ABOVE_TOKENS
}

/// The `tool_search` definition; `names` are every tool on offer, sorted.
pub(super) fn search_definition(names: &[&str]) -> Value {
    let mut catalog = String::new();
    let mut listed = 0;
    for name in names {
        if catalog.len() + name.len() + 1 > CATALOG_CHARS {
            break;
        }
        if listed > 0 {
            catalog.push(' ');
        }
        catalog.push_str(name);
        listed += 1;
    }
    if listed < names.len() {
        catalog.push_str(&format!(" (and {} more)", names.len() - listed));
    }
    json!({
        "type": "function",
        "function": {
            "name": TOOL_SEARCH,
            "description": format!("Load tools from connected MCP servers. Their definitions are not sent until loaded. Give tool names or keywords; matching tools can be called from your next step. Tools: {catalog}"),
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Tool names or keywords."},
                    "limit": {"type": "integer", "description": "Most tools to load (1-10). Default 5."}
                },
                "required": ["query"]
            }
        }
    })
}

/// One tool that can be searched for.
pub(super) struct Searchable<'a> {
    pub(super) exposed: &'a str,
    pub(super) tool: &'a str,
    pub(super) server: &'a str,
    pub(super) description: &'a str,
}

/// Positions of the tools that answer `args.query`, best first. Tools named exactly are all
/// returned; keyword matches fill up to the limit.
pub(super) fn search(args: &Value, tools: &[Searchable<'_>]) -> Vec<usize> {
    let query = args["query"].as_str().unwrap_or_default().to_lowercase();
    let limit = args["limit"].as_u64().map_or(DEFAULT_MATCHES, |limit| {
        (limit as usize).clamp(1, MAX_MATCHES)
    });
    let terms: Vec<&str> = query
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|term| !term.is_empty())
        .collect();
    let mut scored: Vec<(usize, usize)> = Vec::new();
    for (index, tool) in tools.iter().enumerate() {
        let exposed = tool.exposed.to_lowercase();
        let name = tool.tool.to_lowercase();
        let server = tool.server.to_lowercase();
        let description = tool.description.to_lowercase();
        let score: usize = terms
            .iter()
            .map(|term| {
                if *term == exposed || *term == name {
                    1_000
                } else if exposed.contains(term) || name.contains(term) {
                    4
                } else if server.contains(term) {
                    2
                } else {
                    usize::from(description.contains(term))
                }
            })
            .sum();
        if score > 0 {
            scored.push((score, index));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let exact = scored.iter().filter(|(score, _)| *score >= 1_000).count();
    scored.truncate(limit.max(exact.min(MAX_MATCHES)));
    scored.into_iter().map(|(_, index)| index).collect()
}

static LOADED: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

/// Tools a conversation loaded in earlier turns.
pub(super) fn recall(conversation: &str) -> Vec<String> {
    let loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    loaded
        .iter()
        .find(|(key, _)| key == conversation)
        .map(|(_, names)| names.clone())
        .unwrap_or_default()
}

pub(super) fn remember(conversation: &str, names: &[String]) {
    let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    loaded.retain(|(key, _)| key != conversation);
    if loaded.len() >= REMEMBERED {
        loaded.remove(0);
    }
    loaded.push((conversation.to_string(), names.to_vec()));
}
