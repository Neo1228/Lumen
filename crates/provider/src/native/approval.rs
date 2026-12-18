use super::error::ToolError;
use crate::native::fs_tools::{
    ToolOutcome, tool_file_hash, tool_glob, tool_list_dir, tool_read_file, tool_replace_in_file,
    tool_search_files, tool_write_file,
};
use crate::native::shell::tool_run_command;
use crate::types::{ApprovalDecision, ApprovalHook, ApprovalRequest, HarnessMode};
use serde_json::Value;
use std::path::Path;

pub(super) fn requires_approval(name: &str) -> bool {
    crate::mcp::is_mcp_tool_name(name)
        || matches!(name, "write_file" | "replace_in_file" | "run_command")
}

pub(super) fn plan_denied(mode: HarnessMode, name: &str) -> bool {
    mode == HarnessMode::Plan
        && (crate::mcp::is_mcp_tool_name(name)
            || matches!(name, "write_file" | "replace_in_file" | "run_command"))
}

pub(super) fn plan_denial_detail(name: &str) -> String {
    if let Some((server, tool)) = crate::mcp::parse_mcp_tool_name(name) {
        format!(
            "MCP tool '{tool}' from server '{server}' not permitted in Plan mode; MCP tools are disabled in Plan mode"
        )
    } else if crate::mcp::is_mcp_tool_name(name) {
        format!("{name} not permitted in Plan mode; MCP tools are disabled in Plan mode")
    } else {
        format!(
            "{name} not permitted in Plan mode; only list_dir, read_file, search_files, and glob are allowed"
        )
    }
}

pub(super) fn check_tool_approval(
    mode: HarnessMode,
    name: &str,
    detail: &str,
    hook: Option<&ApprovalHook>,
) -> Result<(), ToolError> {
    if mode != HarnessMode::Build || !requires_approval(name) {
        return Ok(());
    }
    let Some(hook) = hook else {
        return Ok(());
    };
    match hook(ApprovalRequest {
        tool: name.to_string(),
        detail: detail.to_string(),
    }) {
        ApprovalDecision::Approve => Ok(()),
        ApprovalDecision::Deny => Err(format!("{name} denied by user approval").into()),
    }
}

pub(super) fn execute_tool(
    root: &Path,
    mode: HarnessMode,
    name: &str,
    args: &Value,
) -> ToolOutcome {
    if plan_denied(mode, name) {
        return ToolOutcome::Denied(plan_denial_detail(name));
    }
    let allow_outside = mode == HarnessMode::Full;
    match name {
        "list_dir" => tool_list_dir(root, args, allow_outside),
        "read_file" => tool_read_file(root, args, allow_outside),
        "write_file" => tool_write_file(root, args, allow_outside),
        "file_hash" => tool_file_hash(root, args, allow_outside),
        "replace_in_file" => tool_replace_in_file(root, args, allow_outside),
        "search_files" => tool_search_files(root, args, allow_outside),
        "glob" => tool_glob(root, args, allow_outside),
        "run_command" => tool_run_command(root, args),
        other => ToolOutcome::Error(format!("unknown tool: {other}")),
    }
}
