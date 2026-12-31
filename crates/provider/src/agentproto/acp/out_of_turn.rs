//! What Lumen asks an ACP agent outside a turn: the options a session would start with
//! (`session/options`), so models show before the first message, and a rename
//! (`session/set_title`).

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::config_options::{Offered, offered};
use super::{AcpAgent, AgentCaps, client_capabilities, parse_caps};
use crate::ProviderRegistry;
use crate::agentproto::pinned;
use crate::agentproto::wire::Wire;
use crate::discovery;

/// How long one reply may take: these calls run off the UI thread.
const REPLY_TIMEOUT: Duration = Duration::from_secs(20);

/// Start `agent` in `cwd` and initialize it.
fn connect(agent: &AcpAgent, cwd: &Path) -> Option<(Wire, AgentCaps)> {
    let mut cmd = lumen_common::proc::command(lumen_common::host::program(&agent.command));
    cmd.args(&agent.args).current_dir(cwd);
    for (key, value) in agent.quirks.env {
        cmd.env(key, value);
    }
    for (key, value) in &agent.env {
        cmd.env(key, value);
    }
    let mut wire = Wire::spawn(cmd).ok()?;
    let caps = initialize(&mut wire)?;
    Some((wire, caps))
}

/// One request and its result; `None` for an error reply or silence.
fn request(wire: &mut Wire, id: u64, method: &str, params: Value) -> Option<Value> {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let mut reply = discovery::converse(wire, &[message], REPLY_TIMEOUT, |value| {
        (value.get("id") == Some(&json!(id)) && value.get("method").is_none())
            .then(|| value.clone())
    })?;
    reply.get_mut("result").map(Value::take)
}

fn initialize(wire: &mut Wire) -> Option<AgentCaps> {
    request(wire, 1, "initialize", client_capabilities()).map(|result| parse_caps(&result))
}

/// The options a new session would start with: empty for an agent that cannot say, `None` when
/// the one that can did not answer.
pub(super) fn session_options(wire: &mut Wire, caps: &AgentCaps, cwd: &Path) -> Option<Offered> {
    if !caps.options {
        return Some(Offered::default());
    }
    let params = json!({"cwd": cwd.to_string_lossy()});
    request(wire, 2, "session/options", params).map(|result| offered(&result["configOptions"]))
}

/// Rename a stored session in an agent that takes titles.
pub(super) fn set_title(wire: &mut Wire, caps: &AgentCaps, session_id: &str, title: &str) -> bool {
    caps.set_title
        && request(
            wire,
            2,
            "session/set_title",
            json!({"sessionId": session_id, "title": title}),
        )
        .is_some()
}

/// Ask `agent` what a session would offer; `None` when it could not be asked. Blocks while the
/// agent starts.
fn probe(agent: &AcpAgent, cwd: &Path) -> Option<Offered> {
    let _ = std::fs::create_dir_all(cwd);
    let (mut wire, caps) = connect(agent, cwd)?;
    let found = session_options(&mut wire, &caps, cwd);
    wire.kill();
    found
}

/// Send `title` to the agent that holds `session_id`. Blocks while the agent starts.
fn rename(agent: &AcpAgent, cwd: &Path, session_id: &str, title: &str) -> bool {
    let Some((mut wire, caps)) = connect(agent, cwd) else {
        return false;
    };
    let renamed = set_title(&mut wire, &caps, session_id, title);
    wire.kill();
    renamed
}

impl ProviderRegistry {
    /// The installed program of the ACP agent behind `provider`, unless policy forbids it.
    fn allowed_agent(&self, provider: &str) -> Option<&AcpAgent> {
        lumen_common::admin_policy::current()
            .check_provider(provider)
            .ok()?;
        self.acp_agents
            .iter()
            .find(|resolved| resolved.provider == provider)?
            .agent
            .as_ref()
    }

    /// Whether listing `provider`'s options would start its agent: the cached answer is a day
    /// old, from another build of the program, or missing.
    #[must_use]
    pub fn agent_options_due(&self, provider: &str) -> bool {
        self.allowed_agent(provider).is_some_and(|agent| {
            let stamp = discovery::binary_stamp(&agent.command);
            !discovery::is_fresh(&self.data_dir, provider, &stamp)
        })
    }

    /// Start `provider`'s agent and cache what a session would offer. Blocks while it starts.
    /// `Some(true)` means discovering again would show something new, `None` that the agent
    /// could not be asked. A program that changed and waits for approval is not started.
    pub fn list_agent_options(&self, provider: &str) -> Option<bool> {
        let Some(agent) = self.allowed_agent(provider) else {
            return Some(false);
        };
        if pinned::needs_approval(&agent.command) {
            return Some(false);
        }
        let stamp = discovery::binary_stamp(&agent.command);
        let found = probe(agent, &self.data_dir)?;
        Some(discovery::record_probe(
            &self.data_dir,
            provider,
            stamp,
            found.models,
            found.speed,
        ))
    }

    /// Give the agent behind `provider` the new title of its session. Blocks while the agent
    /// starts; `false` when it was not renamed there.
    pub fn rename_agent_session(&self, provider: &str, session_id: &str, title: &str) -> bool {
        self.allowed_agent(provider)
            .filter(|agent| !pinned::needs_approval(&agent.command))
            .is_some_and(|agent| rename(agent, &self.data_dir, session_id, title))
    }
}

#[cfg(test)]
#[path = "out_of_turn_tests.rs"]
mod tests;
