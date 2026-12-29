//! Help text.

use super::*;

/// True when `args` asks for help (`--help`/`-h` anywhere after the command).
pub(crate) fn wants_help(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--help" || arg == "-h")
}

/// Detailed help for one command (`lumen <cmd> --help`).
pub(crate) fn command_help(command: &Command) -> String {
    let mut out = format!(
        "lumen {}\n\nUsage: lumen {}\n\n{}\n",
        command.name(),
        command.usage(),
        command.summary
    );
    out.push_str("\nOptions:\n");
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut has_help = false;
    let mut has_json = false;
    for flag in command.flags {
        let mut left = String::from(flag.long);
        if let Some(short) = flag.short {
            left = format!("{short}, {left}");
        }
        if let Some(value) = flag.value {
            left.push(' ');
            left.push_str(value);
        }
        has_help |= flag.long == "--help";
        has_json |= flag.long == "--json";
        rows.push((left, flag.help.to_owned()));
    }
    if !has_help {
        rows.insert(
            0,
            ("--help".to_owned(), "Show this help message".to_owned()),
        );
    }
    if !has_json {
        rows.insert(
            1,
            ("--json".to_owned(), "Emit machine-readable JSON".to_owned()),
        );
    }
    for (left, help) in rows {
        if left.chars().count() < 23 {
            out.push_str(&format!("  {left:<23} {help}\n"));
        } else {
            out.push_str(&format!("  {left} {help}\n"));
        }
    }
    out.push_str("\nNotes:\n  Exit codes: 0 success, 1 failure; `lumen plugin` adds 2 invalid and 3 approval needed.\n  caller.lumenSessionId is this agent's Lumen session ID, as Lumen resolved it, when the agent runs as a Lumen session; otherwise caller is omitted.\n");
    out.push_str(&format!("\nExamples:\n  $ lumen {}\n", command.usage()));
    out
}

/// Help for a command group (`lumen mcp --help`): its direct child commands.
pub(crate) fn group_help(group: &[String]) -> Option<String> {
    let prefix = group.join(" ");
    let members: Vec<&Command> = COMMANDS
        .iter()
        .filter(|command| {
            command.path.len() > group.len()
                && command
                    .path
                    .iter()
                    .zip(group.iter().map(String::as_str))
                    .all(|(want, got)| *want == got)
        })
        .collect();
    if members.is_empty() {
        return None;
    }
    let mut out =
        format!("lumen {prefix}\n\nUsage: lumen {prefix} <command> [options]\n\nCommands:\n");
    let width = members
        .iter()
        .map(|command| command.path[group.len()..].join(" ").len())
        .max()
        .unwrap_or(0)
        .max(18);
    for command in &members {
        let rest = command.path[group.len()..].join(" ");
        out.push_str(&format!("  {rest:<width$} {}\n", command.summary));
    }
    out.push_str(&format!(
        "\nRun `lumen {prefix} <command> --help` for command-specific usage.\n"
    ));
    Some(out)
}

/// Resolve `lumen help ...` or `lumen <command...> --help` to help text and its exit code.
/// An unknown path prints the reference-style `Unknown command:` block plus root help and exits 1.
pub(crate) fn resolve_help(words: &[String]) -> Result<(String, i32), CliError> {
    if words.is_empty() {
        return Ok((help_text(), 0));
    }
    if let Some((command, used)) = find(words) {
        if used == words.len() {
            return Ok((command_help(command), 0));
        }
        if let Some(help) = group_help(&words[..used]) {
            return Ok((help, 0));
        }
        return Ok((command_help(command), 0));
    }
    if let Some(help) = group_help(words) {
        return Ok((help, 0));
    }
    Ok((help_for_unknown(words), 1))
}

pub(crate) fn help_for_unknown(words: &[String]) -> String {
    let err = unknown_command_error(words);
    let mut out = err.human_text();
    out.push_str("\n\n");
    out.push_str(&help_text());
    out
}

/// Categories used by the root help, matching the reference's Startup/Diagnostics/Agent/Common layout.
pub(crate) fn category(top: &str) -> &'static str {
    match top {
        "status" | "sessions" | "ls" | "open" | "open-url" | "quit" | "window" | "tab"
        | "project" | "workspaces" | "notes" | "runs" | "version" | "help" | "completions" => {
            "Startup"
        }
        "ipc" | "mcp" | "telemetry" | "crash" | "diagnostics" | "terminal-daemon" | "serve"
        | "uninstall" | "remote" | "companion" | "environment" | "host" | "vm" | "update" => {
            "Diagnostics"
        }
        "ask" | "run" | "send" | "agent" | "hook" | "session" | "orchestrate" | "orchestration"
        | "bot" | "automations" | "skills" | "artifacts" | "computer" | "emulator" | "linear"
        | "jira" | "slack" | "google" | "gmail" | "calendar" | "drive" | "docs" | "sheets"
        | "contacts" | "repo" | "worktree" | "reference" | "webhooks" | "account" | "auth"
        | "pair" | "profile" => "Agent Discovery",
        _ => "Common Commands",
    }
}

/// Usage text for `lumen help`: categorized, every command name listed once.
pub(crate) fn help_text() -> String {
    let mut out = String::from("lumen\n\nUsage: lumen <command> [options]\n");
    let sections = [
        "Startup",
        "Diagnostics",
        "Agent Discovery",
        "Common Commands",
    ];
    for section in sections {
        out.push_str(&format!("\n{section}:\n"));
        for command in COMMANDS.iter() {
            if category(command.path[0]) != section {
                continue;
            }
            let summary: String = command.summary.chars().take(88).collect();
            out.push_str(&format!(
                "  {:<26}  {}\n",
                command.name(),
                summary.trim_end_matches('.')
            ));
        }
    }
    out.push_str("\nGlobal flags:\n  -h, --help   Show help for a command or group\n  --json       Machine-readable output on stdout\n");
    out.push_str("Aliases: ls = sessions; run, send = ask; -v, --version = version\n");
    out.push_str("Exit codes: 0 success, 1 failure (or the answer was an error); `lumen plugin` uses 2 for invalid and 3 for approval needed\n");
    out.push_str("With --json, output is one document {id, ok, result, _meta}; errors are {id, ok:false, error}\n");
    out.push_str("Without a command, Lumen opens the desktop app\n");
    out.push_str(
        "  lumen <path|folder> opens it in the desktop window (folders become workspaces)\n",
    );
    out.push_str("  lumen \"lumen://open?path=...&line=N\" opens a file at a line; forwards to a running window\n");
    out
}
