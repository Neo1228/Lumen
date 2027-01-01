//! What follows from a command for the card: whether it takes something away for good, and whether
//! it is an everyday one.

use std::path::Path;

use super::{ApprovalRisk, destructive, routine, script_risk, shell_script};

/// Words in the name of an MCP tool that say it takes something away.
const TAKES_AWAY: &[&str] = &[
    "delete",
    "remove",
    "drop",
    "destroy",
    "truncate",
    "purge",
    "wipe",
    "erase",
    "clear",
    "uninstall",
    "terminate",
    "revoke",
    "unpublish",
    "flush",
    "reset",
];

/// Whether the name of an MCP tool (`mcp__server__deleteRepository`) says it takes something away.
/// The server's own name does not count.
pub(super) fn named_destructive(tool: &str) -> bool {
    let name = tool.rsplit("__").next().unwrap_or(tool);
    let mut word = String::new();
    let mut words = Vec::new();
    let mut lower_before = false;
    for ch in name.chars() {
        if !ch.is_alphanumeric() || (ch.is_uppercase() && lower_before) {
            words.push(std::mem::take(&mut word));
        }
        lower_before = ch.is_lowercase() || ch.is_numeric();
        if ch.is_alphanumeric() {
            word.extend(ch.to_lowercase());
        }
    }
    words.push(word);
    words.iter().any(|word| TAKES_AWAY.contains(&word.as_str()))
}

/// What a command removes that is no file of the project.
pub(super) fn taken_away(script: &str) -> Option<ApprovalRisk> {
    let calls = destructive::calls(script);
    (destructive::drops_data(script, &calls) || calls.iter().any(destructive::destroys))
        .then_some(ApprovalRisk::Delete)
}

/// The script of a request that runs a command, `None` for any other tool.
pub(super) fn script_of(tool: &str, detail: &str) -> Option<String> {
    let name = tool.to_ascii_lowercase();
    if !runs_command(&name) {
        return None;
    }
    let body = detail
        .strip_prefix(tool)
        .and_then(|rest| rest.strip_prefix([' ', ':']))
        .unwrap_or(detail);
    Some(shell_script(&name, detail, body))
}

/// Whether a tool of this name, in any case, runs a command line.
#[must_use]
pub fn runs_command(tool: &str) -> bool {
    matches!(
        tool.to_ascii_lowercase().as_str(),
        "bash"
            | "shell"
            | "powershell"
            | "terminal"
            | "exec"
            | "execute"
            | "local_shell"
            | "shell_command"
            | "exec_command"
            | "run_command"
            | "run_commands"
            | "run_shell_command"
            | "run_terminal_cmd"
            | "run_terminal_command"
    )
}

/// Whether what the call takes away is known to be gone for good: a deletion, a forced push, an
/// overwrite outside the project, also behind `sudo` and the like.
#[must_use]
pub fn is_irrevocable(
    risk: Option<ApprovalRisk>,
    tool: &str,
    detail: &str,
    cwd: Option<&Path>,
) -> bool {
    match risk {
        Some(ApprovalRisk::Delete | ApprovalRisk::ForcePush | ApprovalRisk::Overwrite) => true,
        // The warning names one thing; the command may also do the other.
        Some(ApprovalRisk::Elevated | ApprovalRisk::SecretFile | ApprovalRisk::PipeToShell) => {
            script_of(tool, detail).is_some_and(|script| {
                let calls = destructive::calls(&script);
                destructive::drops_data(&script, &calls)
                    || calls.iter().any(|call| {
                        destructive::destroys(call)
                            || destructive::overwrites_outside(call, cwd)
                            || matches!(
                                script_risk(&call.line(), 0),
                                Some(ApprovalRisk::Delete | ApprovalRisk::ForcePush)
                            )
                    })
            })
        }
        _ => false,
    }
}

/// Whether the request runs only everyday commands that read, build or test. `false` for what
/// Lumen cannot tell. `folder`: where it runs, `None` on another computer, whose files and shell
/// are not known.
#[must_use]
pub fn is_routine(tool: &str, detail: &str, folder: Option<&Path>) -> bool {
    // Claude Code's `Bash` is one on every system.
    let posix = tool == "Bash" || (folder.is_some() && cfg!(unix));
    script_of(tool, detail).is_some_and(|script| routine::is_routine(&script, posix, folder))
}
