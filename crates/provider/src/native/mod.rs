mod agent_loop;
mod agent_tools;
mod approval;
mod defs;
mod error;
mod fs_tools;
mod patch;
mod paths;
mod shell;
mod stream;
mod tool_json;
mod web_fetch;
mod workspace_snapshot;

#[cfg(test)]
mod leak_tests;
#[cfg(test)]
mod patch_tests;
#[cfg(test)]
mod security_tests;
#[cfg(test)]
mod tests;

pub(crate) use agent_loop::send_native;
pub(crate) use agent_loop::{max_turns, start_mcp};
pub(crate) use approval::{
    execute_tool_traced, plan_denial_detail, plan_denied, preview_for_call, request_approval,
    requires_approval,
};
pub(crate) use defs::{approval_detail, native_models, tool_definitions_for, tool_summary};
pub(crate) use fs_tools::ToolOutcome;
pub use patch::text_diff_preview;
pub(crate) use patch::{apply_diff_text, apply_selected_hunks, multi_file_preview};
pub use shell::{run_shell_bounded, run_user_shell_bounded};
pub(crate) use tool_json::parse_tool_arguments;

#[cfg(test)]
pub(crate) use paths::{is_within, resolve_tool_path};
