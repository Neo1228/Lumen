mod agent_loop;
mod agent_tools;
mod approval;
mod cancel;
pub(crate) mod command_sandbox;
mod context;
mod defs;
pub(crate) mod direct_roots;
mod error;
mod fs_tools;
pub(crate) mod gate;
mod patch;
mod paths;
mod posix;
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
pub(crate) use agent_loop::{max_turns, start_mcp};
pub(crate) use agent_tools::ToolScope;
pub(crate) use agent_tools::{IMAGE_MARKER, split_image_result};
#[cfg(test)]
pub(crate) use approval::execute_tool;
pub(crate) use approval::{
    asks_first, execute_tool_traced, plan_denial_detail, plan_denied, preview_for_call,
    request_approval, requires_approval,
};
pub(crate) use cancel::current as cancel_current;
pub(crate) use cancel::scope as cancel_scope;
pub use context::head_tail;
pub(crate) use context::{
    Limits, Repeat, RepeatGuard, chars, is_context_overflow, send_with_retry, trim_after_overflow,
};
pub(crate) use defs::escape_controls;
pub(crate) use defs::{approval_detail, native_models, tool_definitions_for, tool_summary};
pub(crate) use fs_tools::ToolOutcome;
#[cfg(test)]
pub(crate) use patch::multi_file_preview;
pub(crate) use patch::{Side, apply_diff_text, apply_selected_hunks, sides_preview};
pub use patch::{line_counts, text_diff_preview};
pub use posix::run_posix_bounded;
pub use shell::{run_shell_bounded, run_user_shell_bounded};
pub(crate) use tool_json::parse_tool_arguments;
pub use tool_server::serve_agent_tools;
pub(crate) use user_input::{
    Vault, definitions as user_input_definitions, is_user_input, run as run_user_input,
    scope as vault_scope,
};
pub(crate) use workspace_snapshot::{
    WorkspaceSnapshot, capture as capture_workspace, diff as diff_workspace,
};

#[cfg(test)]
pub(crate) use paths::{is_within, resolve_tool_path};
