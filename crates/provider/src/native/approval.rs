use super::agent_tools::AgentTool;
use super::defs::{approval_detail, whole_approval_detail};
use super::error::ToolError;
use super::fs_tools::{
    ToolOutcome, preview_write_or_replace, run_replace_in_file, run_write_file, tool_file_hash,
    tool_glob, tool_list_dir, tool_read_file, tool_search_files, tool_symbol_map,
};
use super::patch::{apply_edit, apply_patch, patch_preview};
use super::shell::tool_run_command;
use crate::decide::{Decision, decide};
use crate::types::{
    ApprovalDecision, ApprovalHook, ApprovalPreview, ApprovalRequest, DiagnosticsHook, FileChange,
    HarnessMode,
};
use serde_json::Value;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// What a tool call can do, decided from its name and arguments. It is the one input to both
/// the approval prompt and the Plan-mode refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Changes nothing.
    Reads,
    /// Changes nothing but drives the browser: refused in Plan mode, never asked about.
    Observes,
    /// Changes files, the machine, the browser or a remote service.
    Mutates,
}

/// The built-in tools. A new one cannot run without an entry here and in [`Tool::effect`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    ListDir,
    ReadFile,
    WriteFile,
    ReplaceInFile,
    ApplyPatch,
    Edit,
    FileHash,
    SearchFiles,
    Glob,
    SymbolMap,
    RunCommand,
    WebFetch,
    Todo,
    /// Asks the user to type a secret for the next command.
    RequestSecret,
    /// Waits for a step only the user can do.
    WaitForUser,
    Agent(AgentTool),
}

impl Tool {
    /// `None` for a name this build does not execute.
    pub(crate) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "list_dir" => Self::ListDir,
            "read_file" => Self::ReadFile,
            "write_file" => Self::WriteFile,
            "replace_in_file" => Self::ReplaceInFile,
            "apply_patch" => Self::ApplyPatch,
            "edit" => Self::Edit,
            "file_hash" => Self::FileHash,
            "search_files" => Self::SearchFiles,
            "glob" => Self::Glob,
            "symbol_map" => Self::SymbolMap,
            "run_command" => Self::RunCommand,
            "web_fetch" => Self::WebFetch,
            "todo" => Self::Todo,
            "request_secret" => Self::RequestSecret,
            "wait_for_user" => Self::WaitForUser,
            other => Self::Agent(AgentTool::parse(other)?),
        })
    }

    pub(crate) fn effect(self, args: &Value) -> Effect {
        match self {
            Self::ListDir
            | Self::ReadFile
            | Self::FileHash
            | Self::SearchFiles
            | Self::Glob
            | Self::SymbolMap
            | Self::WebFetch
            // The task list is the plan itself.
            | Self::Todo
            | Self::WaitForUser => Effect::Reads,
            // Its card is the question; refused in Plan mode, where no command runs.
            Self::RequestSecret => Effect::Observes,
            Self::WriteFile
            | Self::ReplaceInFile
            | Self::ApplyPatch
            | Self::Edit
            | Self::RunCommand => Effect::Mutates,
            Self::Agent(tool) => tool.effect(args),
        }
    }
}

/// The effect of any call. MCP tools are opaque, so they count as mutating; an unknown name
/// runs nothing.
fn effect_of(name: &str, args: &Value) -> Effect {
    if crate::mcp::is_mcp_tool_name(name) {
        Effect::Mutates
    } else {
        Tool::parse(name).map_or(Effect::Reads, |tool| tool.effect(args))
    }
}

pub(crate) fn requires_approval(name: &str, args: &Value) -> bool {
    effect_of(name, args) == Effect::Mutates
}

/// Modes in which mutating calls go to the approval hook. In Accept edits the caller's hook
/// approves ordinary edits itself and asks about everything else.
pub(crate) fn asks_first(mode: HarnessMode) -> bool {
    matches!(mode, HarnessMode::Build | HarnessMode::AcceptEdits)
}

pub(crate) fn plan_denied(mode: HarnessMode, name: &str, args: &Value) -> bool {
    mode == HarnessMode::Plan && effect_of(name, args) != Effect::Reads
}

pub(crate) fn plan_denial_detail(name: &str) -> String {
    if let Some((server, tool)) = crate::mcp::parse_mcp_tool_name(name) {
        format!(
            "MCP tool '{tool}' from server '{server}' not permitted in Plan mode; MCP tools are disabled in Plan mode"
        )
    } else if crate::mcp::is_mcp_tool_name(name) {
        format!("{name} not permitted in Plan mode; MCP tools are disabled in Plan mode")
    } else if name == "request_secret" {
        format!("{name} not permitted in Plan mode; no command runs in Plan mode")
    } else if AgentTool::parse(name).is_some() {
        format!(
            "{name} not permitted in Plan mode; browser and computer actions are disabled in Plan mode"
        )
    } else {
        format!(
            "{name} not permitted in Plan mode; only list_dir, read_file, search_files, glob, web_fetch, and todo are allowed"
        )
    }
}

/// The administrator policy's answer for one call of the built-in agent.
pub(crate) fn admin_check(name: &str, args: &Value) -> Result<(), String> {
    lumen_common::admin_policy::current().check_tool(name, super::defs::arg_str(args, "command"))
}

/// Preview for a mutating tool call, computed before asking the user. An error here is returned
/// to the model without prompting: the patch is malformed or cannot apply as written.
pub(crate) fn preview_for_call(
    root: &Path,
    mode: HarnessMode,
    name: &str,
    args: &Value,
) -> Result<Option<ApprovalPreview>, String> {
    let allow_outside = mode == HarnessMode::Full;
    match name {
        "write_file" | "replace_in_file" => {
            preview_write_or_replace(root, name, args, allow_outside)
        }
        "apply_patch" => patch_preview(root, args, allow_outside)
            .map(Some)
            .map_err(|err| err.to_string()),
        "edit" => super::patch::plan_edit(root, args, allow_outside)
            .map(Some)
            .map_err(|err| err.to_string()),
        _ => Ok(None),
    }
}

/// The user turned off asking before each computer action.
fn computer_auto_approved(name: &str) -> bool {
    name.starts_with("computer_")
        && !lumen_computer::ToolSettings::load(&crate::config::lumen_data_dir())
            .computer_ask_each_action
}

/// What let a call that changes something run with nobody asked and no approval hook consulted:
/// `full_access` or `computer_setting`. `None` for a call that asks, and for one that changes
/// nothing. `required` says a gate hook wanted a person. Calls a hook approves are recorded by
/// the host that installed the hook.
pub(crate) fn auto_approved_rule(
    mode: HarnessMode,
    name: &str,
    args: &Value,
    required: bool,
) -> Option<&'static str> {
    let explicit = required
        || (name == "run_command"
            && (super::command_sandbox::asks_for_network(args)
                || super::command_sandbox::asks_to_leave(args)
                || !super::user_input::current().pending_names().is_empty()));
    if explicit || !requires_approval(name, args) {
        None
    } else if mode == HarnessMode::Full {
        Some("full_access")
    } else {
        (asks_first(mode) && computer_auto_approved(name)).then_some("computer_setting")
    }
}

/// Ask the approval hook (when one is installed) for a decision. Returns `Ok(None)` for a full
/// approval, `Ok(Some(ids))` for a hunk selection, and an error with the model-facing detail on
/// denial. `preview` is the same structure the UI showed; selected ids refer to its hunk ids.
/// `required` is why a gate hook wants a person to decide: the call is then asked about in every
/// mode.
pub(crate) fn request_approval(
    mode: HarnessMode,
    name: &str,
    args: &Value,
    detail: String,
    preview: Option<ApprovalPreview>,
    hook: Option<&ApprovalHook>,
    required: Option<String>,
) -> Result<Option<Vec<String>>, ToolError> {
    // Refused before anyone is asked; `execute_untraced` checks again with the raw arguments.
    lumen_common::admin_policy::current().check_tool(name, None)?;
    // A command about to receive a secret the user typed is shown to them first, in every mode.
    let secrets = if name == "run_command" {
        super::user_input::current().pending_names()
    } else {
        Vec::new()
    };
    // Using the network despite the sandbox is for a person to decide, in every mode.
    let network = name == "run_command" && super::command_sandbox::asks_for_network(args);
    // Leaving the sandbox likewise.
    let leaves = name == "run_command" && super::command_sandbox::asks_to_leave(args);
    let contained = name == "run_command" && super::command_sandbox::is_contained(args);
    let explicit = required.is_some() || !secrets.is_empty() || network || leaves;
    let settled = !explicit
        && (!asks_first(mode) || !requires_approval(name, args) || computer_auto_approved(name));
    // Fail closed: unattended callers pass `auto_approve_hook`.
    let hook = match (decide(mode, explicit, settled, hook.is_some()), hook) {
        (Decision::Run, _) => return Ok(None),
        (Decision::Ask, Some(hook)) => hook,
        _ => {
            return Err(format!(
                "{name} denied: approval required but no approval hook is installed"
            )
            .into());
        }
    };
    let has_preview = preview.is_some();
    // With no diff to show, the card's words are what gets approved: all of them. The short
    // form stays for titles and logs.
    let detail = if !has_preview && detail == approval_detail(name, args) {
        whole_approval_detail(name, args)
    } else {
        detail
    };
    let mut request = ApprovalRequest {
        preview,
        ..ApprovalRequest::tool(name, detail)
    };
    request.context.explicit = explicit;
    request.context.reason = required;
    request.context.leaves = leaves;
    request.context.secrets = secrets;
    request.context.network = network;
    // A command that asks to leave is in no sandbox, which its own line says.
    request.context.sandbox =
        (name == "run_command" && !leaves).then(|| super::command_sandbox::standing(args));
    request.context.contained = contained && !explicit;
    request.context.reach = (name == "run_command").then(|| super::command_sandbox::reach_of(args));
    match hook(request) {
        ApprovalDecision::Approve | ApprovalDecision::ApproveAlways => Ok(None),
        ApprovalDecision::Deny => Err(format!("{name} denied by user approval").into()),
        ApprovalDecision::DenyWith(reply) if !reply.trim().is_empty() => {
            Err(format!("{name} denied by user approval: {}", reply.trim()).into())
        }
        ApprovalDecision::DenyWith(_) | ApprovalDecision::Answers(_) => {
            Err(format!("{name} denied by user approval").into())
        }
        ApprovalDecision::ApproveHunks(ids) => {
            if !has_preview {
                Err(format!("{name} denied: partial hunk approval requires a diff preview").into())
            } else if ids.is_empty() {
                Err(format!("{name} denied by user approval (no hunks selected)").into())
            } else {
                Ok(Some(ids))
            }
        }
    }
}

#[cfg(test)]
mod effect_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn closing_or_opening_a_tab_needs_approval_and_is_refused_in_plan_mode() {
        for action in ["new", "close", "switch"] {
            let args = json!({"action": action, "id": "tab-1"});
            assert!(requires_approval("browser_tabs", &args), "{action}");
            assert!(plan_denied(HarnessMode::Plan, "browser_tabs", &args));
        }
        for args in [json!({}), json!({"action": "list"})] {
            assert!(!requires_approval("browser_tabs", &args));
            assert!(!plan_denied(HarnessMode::Plan, "browser_tabs", &args));
        }
        let wait = json!({});
        assert!(!requires_approval("browser_wait", &wait));
        assert!(plan_denied(HarnessMode::Plan, "browser_wait", &wait));
        assert!(requires_approval("mcp__server__tool", &wait));
    }
}

#[cfg(test)]
mod auto_approved_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_change_full_access_ran_unprompted_names_a_rule() {
        let args = json!({"command": "ls"});
        let rule = |mode, name, required| auto_approved_rule(mode, name, &args, required);
        assert_eq!(
            rule(HarnessMode::Full, "run_command", false),
            Some("full_access")
        );
        assert_eq!(rule(HarnessMode::Full, "read_file", false), None);
        // A gate hook sent it to a card, which the transcript keeps itself.
        assert_eq!(rule(HarnessMode::Full, "run_command", true), None);
        assert_eq!(rule(HarnessMode::Build, "run_command", false), None);
        assert_eq!(rule(HarnessMode::Plan, "run_command", false), None);
    }
}

#[cfg(test)]
mod accept_edits_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn accept_edits_still_asks_the_hook_about_commands_and_mcp_tools() {
        let hook: ApprovalHook = Arc::new(|_| ApprovalDecision::Deny);
        for name in ["run_command", "mcp__x__y", "write_file"] {
            assert!(
                check_tool_approval(HarnessMode::AcceptEdits, name, "d", Some(&hook)).is_err(),
                "{name}"
            );
        }
    }
}

#[cfg(test)]
pub(crate) fn check_tool_approval(
    mode: HarnessMode,
    name: &str,
    detail: &str,
    hook: Option<&ApprovalHook>,
) -> Result<(), ToolError> {
    let detail = detail.to_string();
    request_approval(mode, name, &Value::Null, detail, None, hook, None).map(|_| ())
}

fn execute_untraced(
    root: &Path,
    mode: HarnessMode,
    name: &str,
    args: &Value,
    selection: Option<&[String]>,
) -> (ToolOutcome, Vec<FileChange>) {
    if plan_denied(mode, name, args) {
        return (ToolOutcome::Denied(plan_denial_detail(name)), Vec::new());
    }
    if let Err(reason) = admin_check(name, args) {
        return (ToolOutcome::Denied(reason), Vec::new());
    }
    let allow_outside = mode == HarnessMode::Full;
    let Some(tool) = Tool::parse(name) else {
        let unknown = format!("unknown tool: {name}");
        return (ToolOutcome::Error(unknown), Vec::new());
    };
    match tool {
        Tool::ListDir => (tool_list_dir(root, args, allow_outside), Vec::new()),
        Tool::ReadFile => (tool_read_file(root, args, allow_outside), Vec::new()),
        Tool::WriteFile => {
            let preview = preview_write_or_replace(root, name, args, allow_outside)
                .ok()
                .flatten();
            if let Some(ids) = selection {
                let all_selected = preview.as_ref().is_none_or(|preview| {
                    preview
                        .files
                        .iter()
                        .flat_map(|file| file.hunks.iter())
                        .all(|hunk| ids.iter().any(|id| id == &hunk.id))
                });
                if !all_selected {
                    return match apply_write_selection(root, args, allow_outside, ids) {
                        Ok(run) => (run.outcome, run.change.into_iter().collect()),
                        Err(err) => (ToolOutcome::Error(err.to_string()), Vec::new()),
                    };
                }
            }
            let run = run_write_file(root, args, allow_outside);
            (run.outcome, run.change.into_iter().collect())
        }
        Tool::ReplaceInFile => {
            let preview = preview_write_or_replace(root, name, args, allow_outside)
                .ok()
                .flatten();
            if let Some(ids) = selection {
                let all_selected = preview.as_ref().is_none_or(|preview| {
                    preview
                        .files
                        .iter()
                        .flat_map(|file| file.hunks.iter())
                        .all(|hunk| ids.iter().any(|id| id == &hunk.id))
                });
                if !all_selected {
                    return match apply_replace_selection(root, args, allow_outside, ids) {
                        Ok(run) => (run.outcome, run.change.into_iter().collect()),
                        Err(err) => (ToolOutcome::Error(err.to_string()), Vec::new()),
                    };
                }
            }
            let run = run_replace_in_file(root, args, allow_outside);
            (run.outcome, run.change.into_iter().collect())
        }
        Tool::ApplyPatch => {
            let result = apply_patch(root, args, allow_outside, selection);
            (result.outcome, result.changes)
        }
        Tool::Edit => {
            let result = apply_edit(root, args, allow_outside, selection);
            (result.outcome, result.changes)
        }
        Tool::FileHash => (tool_file_hash(root, args, allow_outside), Vec::new()),
        Tool::SearchFiles => (tool_search_files(root, args, allow_outside), Vec::new()),
        Tool::Glob => (tool_glob(root, args, allow_outside), Vec::new()),
        Tool::SymbolMap => (tool_symbol_map(root, args, allow_outside), Vec::new()),
        Tool::RunCommand => {
            let before = super::workspace_snapshot::capture(root);
            let outcome = tool_run_command(root, args);
            let after = super::workspace_snapshot::capture(root);
            (outcome, super::workspace_snapshot::diff(&before, &after))
        }
        Tool::WebFetch => (crate::native::web_fetch::tool_web_fetch(args), Vec::new()),
        Tool::Todo => (crate::todo::tool_todo(root, args), Vec::new()),
        // They need the person at the screen; the agent loop answers them before this.
        Tool::RequestSecret | Tool::WaitForUser => (
            ToolOutcome::Error(format!("{name} is only available to the main agent")),
            Vec::new(),
        ),
        Tool::Agent(_) => (super::agent_tools::execute(root, name, args), Vec::new()),
    }
}

/// Partial approval for `write_file`: apply only the selected preview hunks to the existing file.
fn apply_write_selection(
    root: &Path,
    args: &Value,
    allow_outside: bool,
    ids: &[String],
) -> Result<super::fs_tools::FileToolRun, ToolError> {
    use super::fs_tools::{MAX_FILE_CONTENT_BYTES, write_atomic};
    use super::paths::{protected_write_target, resolve_tool_path};
    use lumen_common::text_encoding;
    let path = super::defs::arg_str(args, "path")
        .filter(|path| !path.trim().is_empty())
        .ok_or_else(|| ToolError::Message("write_file requires a non-empty path".to_string()))?;
    let content = super::defs::arg_str(args, "content")
        .ok_or_else(|| ToolError::Message("write_file requires string content".to_string()))?;
    if content.len() > MAX_FILE_CONTENT_BYTES {
        return Err("write_file content exceeds 1 MB limit".into());
    }
    let target = resolve_tool_path(root, path, allow_outside)?;
    if !allow_outside && let Some(protected) = protected_write_target(root, path, &target) {
        return Err(
            format!("write_file refuses to modify {protected} inside the workspace").into(),
        );
    }
    let original = std::fs::read(&target).ok();
    let (before, encoding) = match original
        .as_deref()
        .and_then(|bytes| text_encoding::decode(bytes).ok())
    {
        Some((text, encoding)) => (Some(text), encoding),
        None => (None, Default::default()),
    };
    let preview = preview_write_or_replace(root, "write_file", args, allow_outside)?
        .ok_or_else(|| ToolError::Message("write_file preview is empty".to_string()))?;
    let updated = super::patch::apply_preview_selection(before.as_deref(), &preview, ids, content)?;
    if let Some(parent) = target.parent()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| ToolError::Message(format!("write_file failed to create dir: {err}")))?;
    }
    let after = text_encoding::encode_over(&updated, encoding);
    write_atomic(&target, &after)
        .map_err(|err| ToolError::Message(format!("write_file failed: {err}")))?;
    let outcome = ToolOutcome::Done(format!(
        "wrote {} bytes to {} hash={}",
        after.len(),
        target.display(),
        super::fs_tools::content_hash(&after)
    ));
    let rel = target
        .strip_prefix(root)
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/"));
    let change = rel.map(|path| {
        let (added, removed) =
            super::patch::tally_change(before.as_deref().unwrap_or(""), &updated);
        FileChange {
            path,
            before: original.into(),
            after: Some(after).into(),
            added,
            removed,
            executable: false,
        }
    });
    Ok(super::fs_tools::FileToolRun { outcome, change })
}

fn apply_replace_selection(
    root: &Path,
    args: &Value,
    allow_outside: bool,
    ids: &[String],
) -> Result<super::fs_tools::FileToolRun, ToolError> {
    use super::fs_tools::write_atomic;
    use super::paths::{protected_write_target, resolve_tool_path};
    use lumen_common::text_encoding;
    let path = super::defs::arg_str(args, "path")
        .filter(|path| !path.trim().is_empty())
        .ok_or_else(|| {
            ToolError::Message("replace_in_file requires a non-empty path".to_string())
        })?;
    let target = resolve_tool_path(root, path, allow_outside)?;
    if !allow_outside && let Some(protected) = protected_write_target(root, path, &target) {
        return Err(
            format!("replace_in_file refuses to modify {protected} inside the workspace").into(),
        );
    }
    let original = std::fs::read(&target)
        .map_err(|err| ToolError::Message(format!("replace_in_file read failed: {err}")))?;
    let (before, encoding) = text_encoding::decode(&original)
        .map_err(|err| ToolError::Message(format!("replace_in_file read failed: {err}")))?;
    let preview = preview_write_or_replace(root, "replace_in_file", args, allow_outside)?
        .ok_or_else(|| ToolError::Message("replace_in_file preview is empty".to_string()))?;
    let new_text = super::defs::arg_str(args, "new_text").unwrap_or("");
    let updated = super::patch::apply_preview_selection(Some(&before), &preview, ids, new_text)?;
    let after = text_encoding::encode_over(&updated, encoding);
    write_atomic(&target, &after)
        .map_err(|err| ToolError::Message(format!("replace_in_file write failed: {err}")))?;
    let outcome = ToolOutcome::Done(format!(
        "replaced selected hunks in {} ({} -> {} bytes) hash={}",
        target.display(),
        original.len(),
        after.len(),
        super::fs_tools::content_hash(&after)
    ));
    let rel = target
        .strip_prefix(root)
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/"));
    let change = rel.map(|path| {
        let (added, removed) = super::patch::tally_change(&before, &updated);
        FileChange {
            path,
            before: Some(original).into(),
            after: Some(after).into(),
            added,
            removed,
            executable: false,
        }
    });
    Ok(super::fs_tools::FileToolRun { outcome, change })
}

/// Execute a built-in tool after approval and return the file changes it made (for checkpoints).
pub(crate) fn execute_tool_traced(
    root: &Path,
    mode: HarnessMode,
    name: &str,
    args: &Value,
    selection: Option<&[String]>,
) -> (ToolOutcome, Vec<FileChange>) {
    execute_untraced(root, mode, name, args, selection)
}

/// Errors listed per edit and characters kept of each message.
const MAX_ERRORS: usize = 10;
const MAX_ERROR_CHARS: usize = 200;

/// Absolute paths of the files an edit tool left on disk; empty for every other tool, so only an
/// edit ever waits for the language server.
pub(crate) fn edited_files(root: &Path, name: &str, changes: &[FileChange]) -> Vec<PathBuf> {
    if !matches!(
        Tool::parse(name),
        Some(Tool::WriteFile | Tool::ReplaceInFile | Tool::ApplyPatch | Tool::Edit)
    ) {
        return Vec::new();
    }
    changes
        .iter()
        .filter(|change| change.after != crate::types::FileContent::Absent)
        .map(|change| root.join(&change.path))
        .collect()
}

/// What to append to the result of the edit that wrote `files`: the new errors, compact and capped.
pub(crate) fn post_edit_errors(
    hook: Option<&DiagnosticsHook>,
    files: &[PathBuf],
) -> Option<String> {
    let hook = hook.filter(|_| !files.is_empty())?;
    let errors = hook(files);
    if errors.is_empty() {
        return None;
    }
    let mut report =
        "\nLanguage server errors after this edit (fix the ones your change caused):".to_string();
    for error in errors.iter().take(MAX_ERRORS) {
        let message = error
            .message
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let message: String = message.chars().take(MAX_ERROR_CHARS).collect();
        let _ = write!(
            report,
            "\n{}:{}:{} {message}",
            error.path, error.line, error.column
        );
    }
    if errors.len() > MAX_ERRORS {
        let _ = write!(report, "\n... {} more", errors.len() - MAX_ERRORS);
    }
    Some(report)
}

#[cfg(test)]
mod post_edit_tests {
    use super::*;
    use crate::types::PostEditError;

    fn change(path: &str, after: Option<&str>) -> FileChange {
        FileChange {
            path: path.into(),
            before: None::<Vec<u8>>.into(),
            after: after.map(|text| text.as_bytes().to_vec()).into(),
            added: 0,
            removed: 0,
            executable: false,
        }
    }

    #[test]
    fn only_edits_of_files_that_still_exist_ask_the_language_server() {
        let changes = [change("a.rs", Some("x")), change("gone.rs", None)];
        let root = Path::new("/w");
        assert_eq!(
            edited_files(root, "apply_patch", &changes),
            [root.join("a.rs")]
        );
        assert!(edited_files(root, "run_command", &changes).is_empty());
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = std::sync::Arc::clone(&asked);
        let hook: DiagnosticsHook = std::sync::Arc::new(move |_| {
            seen.store(true, std::sync::atomic::Ordering::Relaxed);
            Vec::new()
        });
        assert_eq!(post_edit_errors(Some(&hook), &[]), None);
        assert!(!asked.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn errors_are_listed_compactly_and_capped() {
        let hook: DiagnosticsHook = std::sync::Arc::new(|_| {
            (1..=12)
                .map(|line| PostEditError {
                    path: "a.rs".into(),
                    line,
                    column: 1,
                    message: "mismatched\n   types".into(),
                })
                .collect()
        });
        let report = post_edit_errors(Some(&hook), &["/w/a.rs".into()]).unwrap_or_default();
        assert!(report.contains("\na.rs:1:1 mismatched types\n"), "{report}");
        assert!(!report.contains("a.rs:11:"), "{report}");
        assert!(report.ends_with("\n... 2 more"), "{report}");
    }
}

#[cfg(test)]
pub(crate) fn execute_tool(
    root: &Path,
    mode: HarnessMode,
    name: &str,
    args: &Value,
) -> ToolOutcome {
    execute_untraced(root, mode, name, args, None).0
}

#[cfg(test)]
mod count_tests {
    use super::execute_tool_traced;
    use crate::types::HarnessMode;
    use lumen_common::testutil::TestDir;
    use serde_json::json;

    #[test]
    fn every_edit_path_counts_removed_lines() {
        let dir = TestDir::with_prefix("lumen-edit-counts", "overwrite");
        let root = dir.canonical();
        let file = root.join("a.txt");
        let counts = |name: &str, args: serde_json::Value, selection: Option<&[String]>| {
            std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
            let (outcome, changes) =
                execute_tool_traced(&root, HarnessMode::Build, name, &args, selection);
            let said = match outcome {
                super::ToolOutcome::Done(text)
                | super::ToolOutcome::Error(text)
                | super::ToolOutcome::Denied(text) => text,
            };
            assert_eq!(changes.len(), 1, "{name} {selection:?}: {said}");
            (changes[0].added, changes[0].removed)
        };
        let write = json!({"path": "a.txt", "content": "one\n"});
        assert_eq!(counts("write_file", write.clone(), None), (0, 2));
        let all = ["f0.h0".to_owned()];
        assert_eq!(counts("write_file", write, Some(&all)), (0, 2));
        let replace = json!({"path": "a.txt", "old_text": "two\nthree\n", "new_text": "2\n"});
        assert_eq!(counts("replace_in_file", replace.clone(), None), (1, 2));
        assert_eq!(counts("replace_in_file", replace, Some(&all)), (1, 2));
    }
}

#[cfg(test)]
mod whole_detail_tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// The built-in loop's card gets the end of a long command, not only its first screenfuls.
    #[test]
    fn a_long_command_reaches_the_card_whole() {
        let command = format!("{}; rm -rf ~/precious", "echo step; ".repeat(600));
        let args = serde_json::json!({ "command": command });
        let seen = Arc::new(Mutex::new(String::new()));
        let kept = Arc::clone(&seen);
        let hook: ApprovalHook = Arc::new(move |request| {
            *kept.lock().unwrap() = request.detail;
            ApprovalDecision::Deny
        });
        let short = approval_detail("run_command", &args);
        assert!(
            short.ends_with("more characters not shown]"),
            "titles stay short"
        );
        let _ = request_approval(
            HarnessMode::Build,
            "run_command",
            &args,
            short,
            None,
            Some(&hook),
            None,
        );
        assert!(seen.lock().unwrap().ends_with("rm -rf ~/precious"));
    }
}
