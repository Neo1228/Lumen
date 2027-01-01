//! Reading the gate entries of a hook file.

use std::time::Duration;

use serde_json::Value;

use super::pinned::Pinned;
use super::{GATE_EVENTS, STOP_EVENT};
use crate::hooks;

/// How long a gate around a tool call may take unless its entry says otherwise.
pub(super) const TOOL_HOOK_TIMEOUT: Duration = Duration::from_secs(30);

const STOP_HOOK_TIMEOUT: Duration = Duration::from_secs(300);

const DEFAULT_STOP_RETRIES: u64 = 3;

const MAX_STOP_RETRIES: u64 = 10;

#[derive(Clone, Debug)]
pub(super) struct Gate {
    pub(super) event: &'static str,
    pub(super) command: String,
    pub(super) timeout: Duration,
    /// Tool names or `prefix*` patterns; empty matches every tool.
    pub(super) tools: Vec<String>,
    pub(super) retries: u32,
    /// `false` opts this command out of the command sandbox.
    pub(super) sandboxed: bool,
    /// The scripts a pre-tool command ran when the gates were read.
    pub(super) pinned: Option<Pinned>,
}

/// Whether hook file `text` declares any gate.
pub(crate) fn declares_gates(text: &str) -> bool {
    GATE_EVENTS.iter().any(|event| text.contains(event))
}

fn strings(value: &Value) -> Option<Vec<String>> {
    value
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect()
}

pub(super) fn parse(text: &str) -> Option<Vec<Gate>> {
    let parsed = hooks::parse_hooks(text)?;
    let mut gates = Vec::new();
    for event in GATE_EVENTS {
        let Some(entries) = parsed.get(event) else {
            continue;
        };
        let default = if event == STOP_EVENT {
            STOP_HOOK_TIMEOUT
        } else {
            TOOL_HOOK_TIMEOUT
        };
        for entry in entries.as_array()? {
            let config = hooks::parse_entry(entry, default)?;
            let tools = match entry.get("tools") {
                Some(tools) => strings(tools)?,
                None => Vec::new(),
            };
            let retries = match entry.get("retries") {
                Some(retries) => retries.as_u64().filter(|n| *n <= MAX_STOP_RETRIES)?,
                None => DEFAULT_STOP_RETRIES,
            };
            gates.push(Gate {
                event,
                command: config.command,
                timeout: config.timeout,
                tools,
                retries: u32::try_from(retries).ok()?,
                sandboxed: match entry.get("sandbox") {
                    Some(sandboxed) => sandboxed.as_bool()?,
                    None => true,
                },
                pinned: None,
            });
        }
    }
    Some(gates)
}

/// The gate commands of hook file `text` that opt out of the command sandbox. A trust review
/// has to show them: trusting the file lets them run unconfined.
#[must_use]
pub fn unsandboxed(text: &str) -> Vec<String> {
    parse(text)
        .unwrap_or_default()
        .into_iter()
        .filter(|gate| !gate.sandboxed)
        .map(|gate| gate.command)
        .collect()
}
