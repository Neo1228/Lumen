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
    let first = args.first().map(String::as_str)?;
    // A browser or automation invoking `lumen <http url>` (as in $BROWSER) opens it in the app.
    if args.len() == 1 && (first.starts_with("http://") || first.starts_with("https://")) {
        let rewritten = vec!["open-url".to_owned(), "--url".to_owned(), first.to_owned()];
        return Some(match cli::run(&rewritten) {
            Ok(code) => code,
            Err(err) => {
                eprintln!("lumen: {err}");
                err.exit_code()
            }
        });
    }
    match first {
        "remote" => Some(run_remote(&args[1..])),
        "companion" => Some(run_companion(&args[1..])),
        "--version" | "-V" => Some(match cli::run(args) {
            Ok(code) => code,
            Err(err) => {
                eprintln!("lumen: {err}");
                err.exit_code()
            }
        }),
        name if CLI_COMMANDS.contains(&name) => Some(match cli::run(args) {
            Ok(code) => code,
            Err(err) => {
                eprintln!("lumen: {err}");
                if args.iter().any(|arg| arg == "--json") {
                    println!("{}", error_json(&err));
                }
                err.exit_code()
            }
        }),
        _ => None,
    }
}

/// Exit code of a failed command: `2` for a usage error (bad flag, missing argument, unknown command),
/// `1` for anything that went wrong while running (git failed, timeout, I/O).
#[cfg(test)]
fn exit_code_for(err: &str) -> i32 {
    let usage = err.starts_with("error: invalid_argument")
        || err.starts_with("usage:")
        || err.starts_with("unknown command")
        || err.starts_with("unknown flag");
    if usage { 2 } else { 1 }
}

/// `error: <code>: <message>` (the CLI's error convention) as `{"error":{"code":..,"message":..}}`;
/// an error without a code gets `"error"`.
fn error_json(err: &str) -> String {
    let body = err.strip_prefix("error: ").unwrap_or(err);
    let (code, message) = match body.split_once(": ") {
        Some((code, rest))
            if !code.is_empty() && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') =>
        {
            (code, rest)
        }
        _ => ("error", body),
    };
    serde_json::json!({"error": {"code": code, "message": message}}).to_string()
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
    use super::{error_json, exit_code_for};

    #[test]
    fn usage_errors_exit_2_and_runtime_failures_exit_1() {
        for usage in [
            "error: invalid_argument: unknown flag '--x'",
            "usage: lumen ask <prompt>",
            "unknown command 'frobnicate'. Try: lumen help",
        ] {
            assert_eq!(exit_code_for(usage), 2, "{usage}");
        }
        for runtime in [
            "error: git_failed: not a repository",
            "prompt timed out after 300s",
            "error: already_exists: worktree destination exists: /x",
            "workspace is not a directory: /nope",
        ] {
            assert_eq!(exit_code_for(runtime), 1, "{runtime}");
        }
    }

    #[test]
    fn errors_become_one_json_document_with_a_code() {
        assert_eq!(
            error_json("error: invalid_argument: unknown flag '--x'"),
            r#"{"error":{"code":"invalid_argument","message":"unknown flag '--x'"}}"#
        );
        assert_eq!(
            error_json("prompt timed out after 300s"),
            r#"{"error":{"code":"error","message":"prompt timed out after 300s"}}"#
        );
    }
}
