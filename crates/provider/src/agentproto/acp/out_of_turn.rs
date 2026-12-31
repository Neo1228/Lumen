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

/// The options a new session would start with; nothing for an agent that cannot say.
pub(super) fn session_options(wire: &mut Wire, caps: &AgentCaps, cwd: &Path) -> Offered {
    if !caps.options {
        return Offered::default();
    }
    let params = json!({"cwd": cwd.to_string_lossy()});
    request(wire, 2, "session/options", params)
        .map(|result| offered(&result["configOptions"]))
        .unwrap_or_default()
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

/// Ask `agent` what a session would offer. Blocks while the agent starts.
fn probe(agent: &AcpAgent, cwd: &Path) -> (Vec<discovery::CliModel>, Option<bool>) {
    let _ = std::fs::create_dir_all(cwd);
    let Some((mut wire, caps)) = connect(agent, cwd) else {
        return (Vec::new(), None);
    };
    let found = session_options(&mut wire, &caps, cwd);
    wire.kill();
    (found.models, found.speed)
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
    /// The installed ACP agents that may be started without asking anyone.
    fn startable_agents(&self) -> impl Iterator<Item = (&str, &AcpAgent)> {
        let policy = lumen_common::admin_policy::current();
        self.acp_agents.iter().filter_map(move |resolved| {
            let agent = resolved.agent.as_ref()?;
            let allowed = policy.check_provider(&resolved.provider).is_ok()
                && !pinned::needs_approval(&agent.command);
            allowed.then_some((resolved.provider.as_str(), agent))
        })
    }

    /// Ask the ACP agents whose cached answer is stale what a session would offer. Blocks while
    /// they start; `true` means discovering again would show something new.
    pub fn refresh_agent_options(&self) -> bool {
        let mut changed = false;
        for (provider, agent) in self.startable_agents() {
            let stamp = discovery::binary_stamp(&agent.command);
            if discovery::is_fresh(&self.data_dir, provider, &stamp) {
                continue;
            }
            let (models, speed) = probe(agent, &self.data_dir);
            changed |= discovery::record_probe(&self.data_dir, provider, stamp, models, speed);
        }
        changed
    }

    /// Give the agent behind `provider` the new title of its session. Blocks while the agent
    /// starts; `false` when it was not renamed there.
    pub fn rename_agent_session(&self, provider: &str, session_id: &str, title: &str) -> bool {
        self.startable_agents()
            .find(|(id, _)| *id == provider)
            .is_some_and(|(_, agent)| rename(agent, &self.data_dir, session_id, title))
    }
}

#[cfg(test)]
#[path = "out_of_turn_tests.rs"]
mod tests;
