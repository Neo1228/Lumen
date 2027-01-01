//! What Lumen asks an ACP agent outside a turn: the options a session would start with
//! (`session/options`), so models show before the first message, and a rename
//! (`session/set_title`).

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::calls::{AgentCalls, RunningCall};
use super::config_options::{Offered, offered};
use super::{AcpAgent, AgentCaps, client_capabilities, parse_caps};
use crate::ProviderRegistry;
use crate::agentproto::pinned;
use crate::agentproto::wire::Wire;
use crate::discovery;

/// How long one reply may take: these calls run off the UI thread.
const REPLY_TIMEOUT: Duration = Duration::from_secs(20);

/// Start `agent` in `cwd` and initialize it.
fn connect(agent: &AcpAgent, cwd: &Path, call: &RunningCall) -> Option<(Wire, AgentCaps)> {
    let mut cmd = lumen_common::proc::agent_command(lumen_common::host::program(&agent.command));
    cmd.args(&agent.args).current_dir(cwd);
    for (key, value) in agent.quirks.env {
        cmd.env(key, value);
    }
    for (key, value) in &agent.env {
        cmd.env(key, value);
    }
    let mut wire = Wire::spawn(cmd).ok()?;
    let caps = initialize(&mut wire, call)?;
    Some((wire, caps))
}

/// One request and its result; `None` for an error reply, silence or a call that was stopped.
fn request(
    wire: &mut Wire,
    call: &RunningCall,
    id: u64,
    method: &str,
    params: Value,
) -> Option<Value> {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let stopped = || call.stopped();
    let mut reply = discovery::converse_until(wire, &[message], REPLY_TIMEOUT, stopped, |value| {
        (value.get("id") == Some(&json!(id)) && value.get("method").is_none())
            .then(|| value.clone())
    })?;
    reply.get_mut("result").map(Value::take)
}

fn initialize(wire: &mut Wire, call: &RunningCall) -> Option<AgentCaps> {
    request(wire, call, 1, "initialize", client_capabilities()).map(|result| parse_caps(&result))
}

/// The options a new session would start with: empty for an agent that cannot say, `None` when
/// the one that can did not answer.
fn session_options(
    wire: &mut Wire,
    call: &RunningCall,
    caps: &AgentCaps,
    cwd: &Path,
) -> Option<Offered> {
    if !caps.options {
        return Some(Offered::default());
    }
    let params = json!({"cwd": cwd.to_string_lossy()});
    request(wire, call, 2, "session/options", params)
        .map(|result| offered(&result["configOptions"]))
}

/// Rename a stored session in an agent that takes titles.
fn set_title(
    wire: &mut Wire,
    call: &RunningCall,
    caps: &AgentCaps,
    session_id: &str,
    title: &str,
) -> bool {
    let params = json!({"sessionId": session_id, "title": title});
    caps.set_title && request(wire, call, 2, "session/set_title", params).is_some()
}

/// Ask `agent` what a session in `cwd` would offer; `None` when it could not be asked. Blocks
/// while the agent starts.
fn probe(agent: &AcpAgent, cwd: &Path, calls: &AgentCalls) -> Option<Offered> {
    // Declared before the wire, so it is dropped after the agent has ended.
    let call = calls.begin()?;
    let (mut wire, caps) = connect(agent, cwd, &call)?;
    let found = session_options(&mut wire, &call, &caps, cwd);
    wire.kill();
    found
}

/// Send `title` to the agent that holds `session_id`. Blocks while the agent starts.
fn rename(agent: &AcpAgent, cwd: &Path, calls: &AgentCalls, session_id: &str, title: &str) -> bool {
    let Some(call) = calls.begin() else {
        return false;
    };
    let Some((mut wire, caps)) = connect(agent, cwd, &call) else {
        return false;
    };
    let renamed = set_title(&mut wire, &call, &caps, session_id, title);
    wire.kill();
    renamed
}

/// Identifies what is started: the program's build, its arguments and its environment. The
/// environment may hold keys, so only a hash of it is kept.
fn launch_stamp(agent: &AcpAgent) -> String {
    let launch = json!([agent.args, agent.env, agent.quirks.env]).to_string();
    format!(
        "{}#{}",
        discovery::binary_stamp(&agent.command),
        lumen_common::hash::sha256_hex(launch.as_bytes())
    )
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
    /// old, from another program, or missing.
    #[must_use]
    pub fn agent_options_due(&self, provider: &str) -> bool {
        self.allowed_agent(provider).is_some_and(|agent| {
            !discovery::is_fresh(&self.data_dir, provider, &launch_stamp(agent))
        })
    }

    /// Start `provider`'s agent in `cwd` and cache what a session there would offer. Blocks while
    /// it starts. `Some(true)` means discovering again would show something new, `None` that the agent
    /// could not be asked. A program that changed and waits for approval is not started.
    pub fn list_agent_options(
        &self,
        provider: &str,
        cwd: &Path,
        calls: &AgentCalls,
    ) -> Option<bool> {
        let Some(agent) = self.allowed_agent(provider) else {
            return Some(false);
        };
        if pinned::needs_approval(&self.data_dir, &agent.command) {
            return Some(false);
        }
        let stamp = launch_stamp(agent);
        let found = probe(agent, cwd, calls)?;
        Some(discovery::record_probe(
            &self.data_dir,
            provider,
            stamp,
            found.models,
            found.speed,
        ))
    }

    /// Give the agent behind `provider` the new title of its session, which runs in `cwd`. Blocks
    /// while the agent starts; `false` when it was not renamed there.
    pub fn rename_agent_session(
        &self,
        provider: &str,
        session_id: &str,
        title: &str,
        cwd: &Path,
        calls: &AgentCalls,
    ) -> bool {
        self.allowed_agent(provider)
            .filter(|agent| !pinned::needs_approval(&self.data_dir, &agent.command))
            .is_some_and(|agent| rename(agent, cwd, calls, session_id, title))
    }
}

#[cfg(test)]
#[path = "out_of_turn_tests.rs"]
mod tests;
