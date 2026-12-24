//! Minimal Rust-native MCP (Model Context Protocol) stdio client.
//!
//! Configuration is discovered from `.lumen/mcp.json`, `mcp.json` in the
//! working directory (only once the user trusted them: they name programs to run), and
//! `$LUMEN_HOME/mcp.json` (falling back to `~/.lumen/mcp.json`).
//!
//! Transport: stdio, one JSON message per line (MCP 2024-11-05 / 2025-03-26 / 2025-06-18; a legacy
//! `Content-Length` framed server is still read), or MCP Streamable HTTP when a server entry has a
//! `url` (`Mcp-Session-Id` from `initialize`, `application/json` or `text/event-stream` responses).
//! The stdio server's environment is an allow-list, not Lumen's.
//!
//! Lifecycle: `initialize` negotiates the revision, `tools/list` (re-read on
//! `notifications/tools/list_changed`), requests time out with `notifications/cancelled`, a server that
//! dies is restarted with exponential backoff and its in-flight call fails, and live servers are kept
//! between turns of the same workspace.

mod api;
mod auth;
mod client;
mod config;
mod content;
mod error;
mod http_transport;
mod jsonrpc;
mod manager;
mod names;
mod redact;
mod summary;

#[cfg(test)]
mod http_tests;
#[cfg(test)]
mod stub_tests;
#[cfg(test)]
mod tests;

pub use crate::mcp::api::{
    McpPromptArgumentInfo, McpPromptInfo, McpResourceInfo, get_mcp_prompt, list_mcp_prompts,
    list_mcp_resources, map_prompt_arguments, read_mcp_resource,
};
pub(crate) use auth::bearer_for;
pub use auth::{BearerSource, set_mcp_bearer_source};
pub use config::{
    McpConfig, McpServerConfig, load_mcp_config_from_paths, parse_mcp_config,
    pending_workspace_mcp, pending_workspace_mcp_in, trust_workspace_mcp_in,
    untrust_workspace_mcp_in,
};
pub use error::McpError;
pub(crate) use manager::McpManager;
pub use manager::set_shared_processes;
pub(crate) use names::{is_mcp_tool_name, parse_mcp_tool_name};
pub use summary::{count_noun, mcp_config_summary};
