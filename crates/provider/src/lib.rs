//! Multi-provider LLM transport for Lumen.
//!
//! Providers: OpenGateway (OpenAI-compatible SSE), the native agent harness, Codex CLI, Claude Code CLI and Ollama.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

mod chunk;
mod claude;
mod codex;
mod config;
mod emit;
mod http;
mod mcp;
mod native;
mod ollama;
mod openai;
mod process;
mod registry;
mod sse;
mod types;
mod wire;

pub use config::{DataDirEnv, config_problems, lumen_data_dir, lumen_data_dir_for};
pub use mcp::{
    McpConfig, McpError, McpServerConfig, count_noun, discover_mcp_config_paths,
    load_mcp_config_from_paths, mcp_config_summary, parse_mcp_config, pending_workspace_mcp,
    pending_workspace_mcp_in, trust_workspace_mcp, trust_workspace_mcp_in, untrust_workspace_mcp,
    untrust_workspace_mcp_in,
};
pub use native::{run_shell_bounded, run_user_shell_bounded};
pub use registry::ProviderRegistry;
pub use types::{
    ApprovalDecision, ApprovalHook, ApprovalRequest, ChatEvent, ChatMessage, ChatRequest, Effort,
    HarnessMode, ModelSpec, ProviderError, Role, ToolActivity,
};

#[cfg(test)]
mod tests;
