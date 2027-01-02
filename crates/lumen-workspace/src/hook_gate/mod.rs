//! Hooks as policy: commands of `.lumen/hooks.json` that may refuse a tool call
//! (`on_pre_tool_use`), report a failed check back to the model (`on_post_tool_use`) or keep a turn
//! from finishing until a check passes (`on_stop`).
//!
//! They run only under the same workspace trust as every other hook. Unlike the notification
//! hooks they fail closed: a blocking hook that crashes or times out refuses, and once gates were
//! trusted, a hook file that changes, disappears or cannot be read refuses every tool call until
//! the user reviews it (`/hooks trust`) or withdraws the trust (`/hooks untrust`).
//!
//! While the command sandbox is on ([`lumen_common::sandbox`]) a gate runs confined to the folder
//! it runs in, and fails when that cannot be enforced. An entry with `"sandbox": false` runs
//! unconfined; like every other line of the file it counts only once the user trusted it.

use std::path::PathBuf;

use serde_json::Value;

mod checkout;
mod decision;
mod load;
mod matcher;
mod notices;
mod parse;
mod pinned;
#[cfg(test)]
mod plugin_python_tests;
#[cfg(all(test, unix))]
mod plugin_sandbox_tests;
#[cfg(all(test, unix))]
mod plugin_tests;
#[cfg(all(test, unix))]
mod plugin_trust_tests;
pub(crate) mod plugins;
mod run;
mod store;
#[cfg(all(test, unix))]
mod tests;

pub use checkout::main_checkout;
pub use notices::{
    Cause, Unanswered, show_notices_here, take_left, take_unanswered, take_unanswered_in,
};
pub(crate) use notices::{note, note_weaker_sandbox};
use parse::Gate;
pub(crate) use parse::declares_gates;
pub use parse::unsandboxed;
pub(crate) use store::remember;
pub use store::{GATE_STORE, GATE_STORE_BACKUP};

/// Runs before a tool call and may deny it or require the user's approval.
pub const PRE_TOOL_EVENT: &str = "on_pre_tool_use";

/// Runs after a tool call and may report a failed check to the model.
pub const POST_TOOL_EVENT: &str = "on_post_tool_use";

/// Runs when the agent wants to finish its turn.
pub const STOP_EVENT: &str = "on_stop";

const GATE_EVENTS: [&str; 3] = [PRE_TOOL_EVENT, POST_TOOL_EVENT, STOP_EVENT];

/// What the gates say about a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// No objection; the permission mode still applies.
    Allow,
    /// The user has to approve this call themselves.
    Ask(String),
    Deny(String),
}

/// A tool call as the hooks see it.
#[derive(Clone, Copy, Debug)]
pub struct GateCall<'a> {
    pub tool: &'a str,
    pub arguments: &'a Value,
    /// `lumen` for the built-in agent, else the provider id.
    pub agent: &'a str,
    pub subagent: bool,
}

/// A check that does not pass yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopFailure {
    pub message: String,
    /// How often the turn is sent back before it fails.
    pub retries: u32,
}

/// The gates of one workspace, read once so a turn keeps the rules it started with.
#[derive(Clone, Debug, Default)]
pub struct HookGate {
    workspace: PathBuf,
    gates: Vec<Gate>,
    /// Why the trusted gates cannot be applied; every call is refused.
    broken: Option<String>,
    /// Where the sandbox level is stored.
    data_dir: PathBuf,
}
