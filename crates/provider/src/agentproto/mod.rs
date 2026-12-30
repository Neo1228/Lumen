//! Structured agent backends: Lumen speaks the agents' own machine protocols instead of
//! scraping a terminal, so tool calls, approvals, questions, plans and usage arrive as data.
//!
//! * [`acp`]: Agent Client Protocol (JSON-RPC 2.0 over stdio), for every ACP agent.
//! * [`claude`]: Claude Code `stream-json` control protocol (`--permission-prompt-tool stdio`).
//! * [`codex`]: `codex app-server` JSON-RPC.
//!
//! Each backend runs one turn per call: spawn, handshake, resume the stored session, prompt,
//! stream [`ChatEvent`](crate::ChatEvent)s, then tear the process down. Approvals, questions and
//! plan reviews go through the request's approval hook on a helper thread, so cancellation and
//! agent crashes are noticed while the user decides.

pub(crate) mod acp;
mod acp_host;
#[cfg(test)]
mod acp_quirk_tests;
pub(crate) mod acp_quirks;
#[cfg(test)]
mod acp_tests;
pub(crate) mod ask;
pub(crate) mod catalog;
pub(crate) mod claude;
#[cfg(unix)]
#[cfg(test)]
mod claude_gate_tests;
#[cfg(test)]
mod claude_tests;
pub(crate) mod codex;
#[cfg(test)]
mod codex_tests;
pub(crate) mod hosted;
pub(crate) mod lumen_mcp;
mod pinned;
#[cfg(test)]
mod pipeline_tests;
#[cfg(test)]
mod policy_tests;
mod rpc;
#[cfg(test)]
mod spawn_tests;
#[cfg(test)]
mod testkit;
pub(crate) mod wire;

use std::time::Duration;

/// How long the driver waits on its inbox before re-checking cancellation.
pub(crate) const TICK: Duration = Duration::from_millis(25);
/// Longest wait for a protocol handshake step (agents may start MCP servers first).
pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(90);
/// After a cancel request, how long the agent may take to wind the turn down before it is killed.
pub(crate) const CANCEL_GRACE: Duration = Duration::from_secs(8);
