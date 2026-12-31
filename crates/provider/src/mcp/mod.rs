//! Minimal Rust-native MCP (Model Context Protocol) stdio client.
//!
//! Configuration is discovered from `.lumen/mcp.json`, `mcp.json` in the
//! working directory (only once the user trusted them: they name programs to run), and
//! `$LUMEN_HOME/mcp.json` (falling back to `~/.lumen/mcp.json`).
//!
//! Transport: stdio, one JSON message per line (MCP 2024-11-05 to 2026-07-28; a legacy
//! `Content-Length` framed server is still read), or MCP Streamable HTTP when a server entry has a
//! `url` (`Mcp-Session-Id` from `initialize`, `application/json` or `text/event-stream` responses).
//! The stdio server's environment is an allow-list, not Lumen's.
//!
//! Lifecycle: `initialize` negotiates the revision, `tools/list` (re-read on
//! `notifications/tools/list_changed`), requests time out with `notifications/cancelled`, a server that
//! dies is restarted with exponential backoff and its in-flight call fails, and live servers are kept
//! between turns of the same workspace.
//!
//! Revision 2026-07-28 (stateless requests, multi round-trip input, the tasks extension) is found
//! with `server/discover`; a server that does not know it gets the handshake (`modern`). Revision
//! 2025-11-25 is not offered: it lets a server drop an event stream that the client must resume.
//! `subscriptions/listen` is not opened: a modern server's lists are read again once their `ttlMs`
//! has passed.
//!
//! Tool definitions are pinned on first sight and a changed one is withheld until approved
//! (`pins`); large tool sets are loaded on demand (`deferred`). Agent CLIs that are handed the
//! server list connect on their own, so they are handed `lumen mcp proxy` instead (`proxy`), which
//! applies the pins, the administrator policy and the workspace gates.

mod api;
mod auth;
mod catalog;
mod client;
mod config;
mod content;
mod deferred;
mod error;
mod http_transport;
mod jsonrpc;
mod launch;
mod manager;
mod modern;
mod names;
mod pages;
mod pins;
mod proxy;
mod redact;
mod session;
mod skills;
mod summary;

#[cfg(test)]
mod http_tests;
#[cfg(test)]
mod modern_tests;
#[cfg(test)]
mod stub_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trust_tests;

pub use crate::mcp::api::{
    McpPromptArgumentInfo, McpPromptInfo, McpResourceInfo, get_mcp_prompt, list_mcp_prompts,
    list_mcp_resources, map_prompt_arguments, read_mcp_resource,
};
#[cfg(test)]
pub(crate) use auth::TEST_SOURCE;
pub(crate) use auth::bearer_for;
pub use auth::{BearerSource, set_mcp_bearer_source};
pub use config::{
    McpConfig, McpServerConfig, load_mcp_config_from_paths, parse_mcp_config,
    pending_workspace_mcp, pending_workspace_mcp_in, trust_workspace_mcp_in,
    untrust_workspace_mcp_in,
};
#[cfg(test)]
pub(crate) use deferred::TEST_DEFER_OFF;
pub(crate) use deferred::TOOL_SEARCH;
pub use deferred::set_deferred_mcp_tools;
pub use error::McpError;
pub use launch::unpinned_mcp_package;
pub(crate) use manager::McpManager;
pub use manager::set_shared_processes;
pub(crate) use names::{is_mcp_tool_name, parse_mcp_tool_name};
#[cfg(test)]
pub(crate) use pins::TEST_STORE;
pub(crate) use pins::config_dir;
pub(crate) use pins::store_dir as pin_dir;
pub use pins::{
    McpDiffKind, McpDiffLine, McpServerStats, McpToolChange, approve_mcp_tool, mcp_server_stats,
    mcp_tool_changes,
};
pub(crate) use proxy::configured_servers;
pub use proxy::{McpProxyGates, McpProxyOptions, run_mcp_proxy};

/// Whether a model's call to `name` is served by the MCP servers.
pub(crate) fn runs_on_mcp(name: &str) -> bool {
    is_mcp_tool_name(name) || name == TOOL_SEARCH
}
pub use summary::{count_noun, mcp_config_summary};
