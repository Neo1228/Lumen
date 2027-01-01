mod agent_loop;
mod agent_tools;
mod approval;
mod cancel;
pub(crate) mod command_sandbox;
mod context;
mod defs;
mod error;
mod fs_tools;
pub(crate) mod gate;
mod patch;
mod paths;
mod reread;
mod roots;
pub mod routing;
mod shell;
mod stream;
mod subagents;
mod tool_json;
mod tool_server;
pub(crate) mod unseen;
mod user_input;
mod web_fetch;
mod workspace_snapshot;

#[cfg(test)]
mod gate_tests;
#[cfg(all(test, unix))]
mod launcher_tests;
#[cfg(test)]
mod leak_tests;
#[cfg(test)]
mod mcp_tests;
#[cfg(test)]
mod patch_tests;
#[cfg(test)]
mod security_tests;
#[cfg(test)]
mod subagent_tests;
#[cfg(test)]
mod task_scope_tests;
#[cfg(test)]
mod tests;

pub(crate) use agent_loop::images_to_drop;
pub(crate) use agent_loop::send_native;
pub(crate) use agent_loop::web_search_enabled;
pub(crate) use agent_loop::{Answer, PendingCall, Reply, Transport, Used, Wire, drive};
pub(crate) use agent_tools::ToolScope;
pub(crate) use agent_tools::{IMAGE_MARKER, split_image_result};
pub(crate) use approval::auto_approved_rule;
#[cfg(test)]
pub(crate) use approval::{execute_tool, request_approval};
pub(crate) use cancel::current as cancel_current;
#[cfg(test)]
pub(crate) use cancel::scope as cancel_scope;
pub use context::head_tail;
pub(crate) use context::is_context_overflow;
#[cfg(test)]
pub(crate) use context::tool_round;
pub(crate) use defs::escape_controls;
pub(crate) use defs::{native_models, tool_definitions_for};
pub(crate) use fs_tools::ToolOutcome;
#[cfg(test)]
pub(crate) use patch::multi_file_preview;
pub(crate) use patch::{Side, apply_diff_text, apply_selected_hunks, sides_preview};
pub use patch::{line_counts, text_diff_preview};
pub use shell::run_shell_bounded;
pub use tool_server::serve_agent_tools;
pub(crate) use user_input::Vault;
pub(crate) use workspace_snapshot::{
    WorkspaceSnapshot, capture as capture_workspace, diff as diff_workspace,
};

#[cfg(test)]
pub(crate) use paths::{is_within, resolve_tool_path};
