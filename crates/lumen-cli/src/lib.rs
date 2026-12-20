//! Headless entry points for Lumen: the scriptable CLI, the companion utilities, the `serve` daemon and (feature `ssh`) the remote SSH REPL.
//!
//! The desktop binary calls [`dispatch`] first; `None` means no subcommand, so the GUI starts. See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
// No `clippy::print_stdout`: stdout is this crate's product (CLI output).

mod cli;
mod error;
pub mod open;
mod prompt;

#[cfg(feature = "ssh")]
mod remote;

/// First arguments handled by the headless CLI (`cli::run`).
const CLI_COMMANDS: &[&str] = &[
    "status",
    "sessions",
    "ls",
    "ask",
    "run",
    "send",
    "serve",
    "worktree",
    "orchestrate",
    "file",
    "session",
    "plugin",
    "completions",
    "ipc",
    "workspaces",
    "approvals",
    "window",
    "project",
    "notes",
    "runs",
    "browser",
    "open-url",
    "quit",
    "open",
    "mcp",
    "update",
    "telemetry",
    "crash",
    "version",
    "help",
    "agent",
    // Extended reference-compatible command groups.
    "account",
    "agent-context",
    "artifacts",
    "auth",
    "automations",
    "back",
    "bot",
    "calendar",
    "capture",
    "chat",
    "check",
    "claude-teams",
    "clear",
    "click",
    "clipboard",
    "computer",
    "console",
    "contacts",
    "cookie",
    "dblclick",
    "diagnostics",
    "dialog",
    "docs",
    "download",
    "drag",
    "drive",
    "emulator",
    "environment",
    "eval",
    "exec",
    "extension",
    "fill",
    "find",
    "focus",
    "forward",
    "full-screenshot",
    "geolocation",
    "get",
    "gmail",
    "google",
    "goto",
    "highlight",
    "host",
    "hover",
    "inserttext",
    "intercept",
    "is",
    "jira",
    "keypress",
    "linear",
    "mouse",
    "network",
    "orchestration",
    "pair",
    "pdf",
    "ports",
    "profile",
    "reference",
    "reload",
    "repo",
    "screenshot",
    "scroll",
    "scrollintoview",
    "search",
    "select",
    "select-all",
    "set",
    "sheets",
    "skills",
    "slack",
    "snapshot",
    "speech",
    "storage",
    "tab",
    "terminal",
    "terminal-daemon",
    "type",
    "uncheck",
    "upload",
    "viewport",
    "vm",
    "wait",
    "webhooks",
    "workspace",
];

/// Run the subcommand named by `args[0]`, if any. Returns its process exit code, or `None`
/// when the arguments do not name a subcommand and the desktop app should start.
///
/// Exit codes: `2` for usage errors, `1` for runtime failures, otherwise the command's own code
/// (`lumen ask` exits `1` when the answer was an error or empty).
/// Entry point of the small `lumen-orchestrate` binary: agents launched by the orchestrator and
/// scripted tests use it to call `send`, `inbox` and `done` without the desktop binary.
pub fn orchestrate_main() -> i32 {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("orchestrate") {
        args.insert(0, "orchestrate".to_owned());
    }
    match cli::orchestrate::run_orchestrate(&args[1..], None) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("lumen: {err}");
            if args.iter().any(|arg| arg == "--json") {
                println!("{}", error_json(&err));
            }
            err.exit_code()
        }
    }
}

pub fn dispatch(args: &[String]) -> Option<i32> {
    let normalized = normalize_args(args);
    let args = &normalized;
    let first = args.first().map(String::as_str)?;
    // A browser or automation invoking `lumen <http url>` (as in $BROWSER) opens it in the app.
    if args.len() == 1 && (first.starts_with("http://") || first.starts_with("https://")) {
        let rewritten = vec!["open-url".to_owned(), "--url".to_owned(), first.to_owned()];
        return Some(report(cli::run(&rewritten), args));
    }
    if first == "--help" || first == "-h" || first == "--version" || first == "-v" {
        return Some(report(cli::run(args), args));
    }
    if first == "remote" {
        return Some(run_remote(&args[1..]));
    }
    if first == "companion" {
        return Some(run_companion(&args[1..]));
    }
    if CLI_COMMANDS.contains(&first) {
        return Some(report(cli::run(args), args));
    }
    // Window and tooling flags (`--snap`, `--tree`, `--scene`, `--new-window`, ...) belong to
    // the app itself, as do deep links, URLs and paths.
    if first.starts_with('-')
        || first.starts_with("lumen://")
        || first.starts_with("http://")
        || first.starts_with("https://")
        || looks_like_path(first)
    {
        return None;
    }
    // A word that is not a path or a command is an unknown command, not a missing folder.
    Some(report(cli::run(args), args))
}

/// Print a failure the way the caller expects: one JSON document on stdout with `--json`
/// (stderr stays quiet), otherwise the human line on stderr.
fn report(result: Result<i32, error::CliError>, args: &[String]) -> i32 {
    let json = args.iter().any(|arg| arg == "--json");
    match result {
        Ok(code) => code,
        Err(err) => {
            if json {
                println!("{}", error_json(&err));
            } else {
                eprintln!("lumen: {err}");
            }
            err.exit_code()
        }
    }
}

/// Move global flags that precede the command to the end, so `lumen --json status` and
/// `lumen status --json` behave the same.
fn normalize_args(args: &[String]) -> Vec<String> {
    let mut leading = Vec::new();
    let mut rest = Vec::new();
    let mut seen_command = false;
    for arg in args {
        if !seen_command
            && (arg == "--json"
                || arg == "--help"
                || arg == "-h"
                || arg == "--version"
                || arg == "-v"
                || arg == "-V")
        {
            leading.push(arg.clone());
        } else {
            seen_command = true;
            rest.push(arg.clone());
        }
    }
    if rest.is_empty() {
        if leading.iter().any(|arg| arg == "--help" || arg == "-h") {
            return vec!["--help".to_owned()];
        }
        if let Some(version) = leading
            .iter()
            .find(|arg| *arg == "--version" || *arg == "-v" || *arg == "-V")
        {
            return vec![version.clone()];
        }
        return leading;
    }
    let mut out = rest;
    for flag in leading {
        if flag == "--help" || flag == "-h" {
            out.insert(0, "help".to_owned());
        } else {
            out.push(flag);
        }
    }
    out
}

fn looks_like_path(token: &str) -> bool {
    token.starts_with('.')
        || token.starts_with('~')
        || token.contains('/')
        || token.contains('\\')
        || std::path::Path::new(token).exists()
}

/// Exit code of a failed command: all failures exit `1`; `plugin` keeps its contract codes.
#[cfg(test)]
fn exit_code_for(err: &str) -> i32 {
    match err {
        text if text.starts_with("error: plugin_invalid:") => 2,
        text if text.starts_with("error: approval_required:")
            || text.starts_with("error: approval_stale:") =>
        {
            3
        }
        _ => 1,
    }
}

/// A failure in the reference JSON envelope:
/// `{"id":"local","ok":false,"error":{"code":..,"message":..},"_meta":{"runtimeId":null}}`.
fn error_json(err: &str) -> String {
    let body = err.strip_prefix("error: ").unwrap_or(err);
    let (code, message) = match body.split_once(": ") {
        Some((code, rest))
            if !code.is_empty()
                && code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') =>
        {
            (code, rest)
        }
        _ => ("runtime_error", body),
    };
    serde_json::json!({
        "id": "local",
        "ok": false,
        "error": {"code": code, "message": message},
        "_meta": {"runtimeId": null},
    })
    .to_string()
}

/// Text of the subcommand help, printed before the framework's own flags on `--help`.
pub fn help_text() -> String {
    cli::help_text()
}

#[cfg(feature = "ssh")]
fn run_remote(args: &[String]) -> i32 {
    let command = match remote::parse_cli(args) {
        Ok(command) => command,
        Err(err) => {
            eprintln!("lumen remote: {err}");
            return 2;
        }
    };
    match remote::run_cli(command) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("lumen remote: {err}");
            1
        }
    }
}

#[cfg(not(feature = "ssh"))]
fn run_remote(_args: &[String]) -> i32 {
    eprintln!("lumen remote: this build was compiled without the `ssh` feature");
    2
}

fn run_companion(args: &[String]) -> i32 {
    let command = match lumen_companion::companion::parse_args(args) {
        Ok(command) => command,
        Err(err) => {
            eprintln!("lumen companion: {err}");
            return 2;
        }
    };
    let data_dir = lumen_state::default_data_dir();
    match lumen_companion::companion::run(command, &data_dir, &mut std::io::stdout()) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("lumen companion: {err}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{dispatch, error_json, exit_code_for};

    #[test]
    fn failures_exit_1_except_the_plugin_contract_codes() {
        for failure in [
            "error: invalid_argument: unknown flag '--x'",
            "usage: lumen ask <prompt>",
            "unknown command 'frobnicate'. Try: lumen help",
            "error: git_failed: not a repository",
            "prompt timed out after 300s",
            "error: already_exists: worktree destination exists: /x",
            "workspace is not a directory: /nope",
        ] {
            assert_eq!(exit_code_for(failure), 1, "{failure}");
        }
        assert_eq!(exit_code_for("error: plugin_invalid: bad manifest"), 2);
        assert_eq!(exit_code_for("error: approval_required: ask"), 3);
        assert_eq!(exit_code_for("error: approval_stale: changed"), 3);
    }

    #[test]
    fn errors_become_one_json_envelope_with_a_code() {
        assert_eq!(
            error_json("error: invalid_argument: unknown flag '--x'"),
            r#"{"_meta":{"runtimeId":null},"error":{"code":"invalid_argument","message":"unknown flag '--x'"},"id":"local","ok":false}"#
        );
        assert_eq!(
            error_json("prompt timed out after 300s"),
            r#"{"_meta":{"runtimeId":null},"error":{"code":"runtime_error","message":"prompt timed out after 300s"},"id":"local","ok":false}"#
        );
        assert!(error_json("error: Plugin_Err2: kept").contains("\"code\":\"Plugin_Err2\""));
    }

    #[test]
    fn window_and_tooling_flags_are_left_to_the_app() {
        for flag in ["--snap", "--tree", "--scene", "--script", "--new-window"] {
            assert_eq!(dispatch(&[flag.to_owned(), "x".to_owned()]), None, "{flag}");
        }
    }
}
