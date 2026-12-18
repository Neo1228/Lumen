//! Defense-in-depth sandbox: refuses out-of-scope calls even if policy was bypassed.

use lumen_agent_core::{AgentSpec, Error, Result, ToolCall, ToolOutcome};
use lumen_agent_policy::{path_in_scope, url_in_scope};

#[derive(Clone, Debug, Default)]
pub struct SandboxExecutor;

impl SandboxExecutor {
    /// Defense in depth: even if policy is bypassed, the sandbox refuses out-of-scope
    /// filesystem or network operations.
    pub fn execute(&self, agent: &AgentSpec, call: &ToolCall) -> Result<ToolOutcome> {
        match call {
            ToolCall::ReadFile { path } => {
                if path_in_scope(agent, path, true) {
                    Ok(ToolOutcome::Verified("read simulated inside workspace"))
                } else {
                    Err(Error::Scope)
                }
            }
            ToolCall::WriteFile { path, .. } => {
                if path_in_scope(agent, path, false) {
                    Ok(ToolOutcome::Verified("write simulated inside workspace"))
                } else {
                    Err(Error::Scope)
                }
            }
            ToolCall::HttpGet { url } => {
                if url_in_scope(agent, url) {
                    Ok(ToolOutcome::Verified("egress simulated inside allowlist"))
                } else {
                    Err(Error::Scope)
                }
            }
            ToolCall::Shell { .. } => Ok(ToolOutcome::Verified("shell simulated and fenced")),
            ToolCall::SecretRead { .. } => Ok(ToolOutcome::Denied),
            ToolCall::Unknown { .. } => Ok(ToolOutcome::Denied),
        }
    }
}
