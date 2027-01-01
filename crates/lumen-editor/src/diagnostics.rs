//! Lightweight compiler diagnostics (`cargo check` JSON).

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use lumen_common::sandbox::{Tool, Tools};
use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

const MAX_DIAGNOSTICS: usize = 200;

/// How much of what a failed check said is shown.
const FIRST_LINES: usize = 4;
const FIRST_CHARS: usize = 400;
const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
/// Grace period after the compiler exits for pipes to close.
const GRACE: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub severity: String,
    pub message: String,
    pub code: Option<String>,
}

/// Parse `cargo check --message-format=json` output into diagnostics.
fn parse_cargo_json_diagnostics(output: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for line in output.lines() {
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if value.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(message) = value.get("message") else {
            continue;
        };
        let Some(level) = message.get("level").and_then(Value::as_str) else {
            continue;
        };
        let Some(text) = message.get("message").and_then(Value::as_str) else {
            continue;
        };
        let Some(span) = message
            .get("spans")
            .and_then(Value::as_array)
            .and_then(|spans| spans.first())
        else {
            continue;
        };
        let Some(path) = span.get("file_name").and_then(Value::as_str) else {
            continue;
        };
        let code = message
            .get("code")
            .and_then(|code| code.get("code"))
            .and_then(Value::as_str)
            .map(str::to_string);
        diagnostics.push(Diagnostic {
            path: path.to_string(),
            line: json_u32(span.get("line_start")),
            column: json_u32(span.get("column_start")),
            severity: level.to_string(),
            message: text.to_string(),
            code,
        });
    }
    diagnostics
}

fn json_u32(value: Option<&Value>) -> u32 {
    value
        .and_then(Value::as_u64)
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
        .unwrap_or(0)
}

/// What a compiler check found, and what kept it from finding more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    pub diagnostics: Vec<Diagnostic>,
    /// It failed in a way the diagnostics do not show: one line with what the tool said.
    pub failure: Option<String>,
}

/// Run `cargo check --message-format=json --quiet` with a bounded runtime. It builds and runs the
/// build scripts of the project, so it goes through `tools`.
pub fn cargo_diagnostics(tools: &Tools, cwd: &Path, timeout: Duration) -> Checked {
    let args = ["check", "--message-format=json", "--quiet"];
    let ran = command_diagnostics(tools, "cargo", &args, cwd, timeout);
    let diagnostics = parse_cargo_json_diagnostics(&ran.stdout);
    let shown = diagnostics.iter().any(|one| one.severity == "error");
    let failure = ran.failure.filter(|_| !(shown && ran.ended));
    Checked {
        diagnostics,
        failure: failure.map(|why| first_lines(&why)),
    }
}

/// The first lines of `said` that say something, on one line.
#[must_use]
pub fn first_lines(said: &str) -> String {
    let lines = said.lines().map(str::trim).filter(|line| !line.is_empty());
    let text = lines.take(FIRST_LINES).collect::<Vec<_>>().join(" ");
    lumen_common::text::ellipsize_chars(&text, FIRST_CHARS)
}

/// What a command printed, and why it did not succeed.
struct Ran {
    stdout: String,
    failure: Option<String>,
    /// It ended by itself.
    ended: bool,
}

impl Ran {
    fn not_started(why: String) -> Self {
        Self {
            stdout: String::new(),
            failure: Some(why),
            ended: false,
        }
    }
}

/// Run a command with piped, bounded output and a wall-clock timeout. On timeout the whole
/// process tree is killed and any output read so far is returned.
fn command_diagnostics(
    tools: &Tools,
    program: &str,
    args: &[&str],
    cwd: &Path,
    timeout: Duration,
) -> Ran {
    let deadline = std::time::Instant::now()
        .checked_add(timeout)
        .unwrap_or_else(std::time::Instant::now);
    command_diagnostics_until(tools, program, args, cwd, &mut || {
        std::time::Instant::now() >= deadline
    })
}

/// [`command_diagnostics`] with the deadline as a predicate (the test seam of
/// [`lumen_core::proc::capture_until`]).
fn command_diagnostics_until(
    tools: &Tools,
    program: &str,
    args: &[&str],
    cwd: &Path,
    expired: &mut dyn FnMut() -> bool,
) -> Ran {
    let mut command = proc::command(program);
    proc::withhold_lumen_secrets(&mut command);
    command.args(args).current_dir(cwd);
    let (mut command, _hold) = match tools.prepare(command) {
        Ok(Tool { command, hold, .. }) => (command, hold),
        Err(why) => return Ran::not_started(why),
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match proc::spawn_group(&mut command) {
        Ok(child) => child,
        Err(err) => return Ran::not_started(format!("{program}: {err}")),
    };
    let grace = GRACE;
    let captured = proc::capture_until(
        &mut child,
        CaptureLimits {
            timeout: Duration::ZERO,
            max_bytes: MAX_OUTPUT_BYTES,
            grace,
            timeout_grace: grace,
        },
        expired,
    );
    let said = String::from_utf8_lossy(&captured.stderr);
    let (failure, ended) = match captured.outcome {
        WaitOutcome::Exited(status) if status.success() => (None, true),
        WaitOutcome::Exited(status) if said.trim().is_empty() => {
            (Some(format!("{program}: {status}")), true)
        }
        WaitOutcome::Exited(_) => (Some(said.into_owned()), true),
        WaitOutcome::TimedOut => (Some(lumen_i18n::tr("editor_files.check.too_long")), false),
        WaitOutcome::Failed(err) => (Some(format!("{program}: {err}")), false),
    };
    Ran {
        stdout: String::from_utf8_lossy(&captured.stdout).into_owned(),
        failure,
        ended,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cargo_json_messages_and_skips_noise() {
        let output = concat!(
            "{\"reason\":\"compiler-artifact\",\"artifact\":{}}\n",
            "not json\n",
            "{\"reason\":\"compiler-message\",\"message\":{\"level\":\"error\",\"message\":\"mismatched types\",\"code\":{\"code\":\"E0308\"},\"spans\":[{\"file_name\":\"src/main.rs\",\"line_start\":12,\"column_start\":5}]}}\n",
            "{\"reason\":\"compiler-message\",\"message\":{\"level\":\"warning\",\"message\":\"unused variable\",\"code\":null,\"spans\":[{\"file_name\":\"src/lib.rs\",\"line_start\":3,\"column_start\":9}]}}\n",
            "{\"reason\":\"compiler-message\",\"message\":{\"level\":\"error\",\"message\":\"summary\",\"code\":null,\"spans\":[]}}\n",
        );
        let diagnostics = parse_cargo_json_diagnostics(output);
        assert_eq!(diagnostics.len(), 2);
        assert_eq!(
            diagnostics[0],
            Diagnostic {
                path: "src/main.rs".to_string(),
                line: 12,
                column: 5,
                severity: "error".to_string(),
                message: "mismatched types".to_string(),
                code: Some("E0308".to_string()),
            }
        );
        assert_eq!(diagnostics[1].severity, "warning");
        assert_eq!(diagnostics[1].code, None);
    }

    #[test]
    fn a_failure_is_one_line_of_its_first_lines() {
        let said = "    Updating index\n\nerror: no matching package\n  one\n  two\n  three\n";
        assert_eq!(
            first_lines(said),
            "Updating index error: no matching package one two"
        );
        assert!(first_lines(&"x".repeat(5000)).chars().count() <= FIRST_CHARS + 1);
    }

    #[cfg(unix)]
    #[test]
    fn command_diagnostics_returns_partial_output_when_the_tree_outlives_the_timeout() {
        // Ten minutes of sleep: returning at all proves the deadline fires. The deadline is "the shell has
        // printed", so there is no wall-clock race with its start-up.
        let ready = std::env::temp_dir().join(format!("lumen-diag-ready-{}", std::process::id()));
        let _ = std::fs::remove_file(&ready);
        let script = format!(
            "printf partial; : > '{}'; sleep 600 & wait",
            ready.display()
        );
        let out = command_diagnostics_until(
            &Tools::unconfined(Path::new("/tmp")),
            "/bin/sh",
            &["-c", &script],
            Path::new("/tmp"),
            &mut || ready.exists(),
        );
        let _ = std::fs::remove_file(&ready);
        assert_eq!(out.stdout, "partial");
        assert!(out.failure.is_some() && !out.ended);
    }

    #[test]
    fn a_missing_program_is_a_failure() {
        let out = command_diagnostics(
            &Tools::unconfined(Path::new("/tmp")),
            "lumen-definitely-missing-program",
            &[],
            Path::new("/tmp"),
            Duration::from_secs(1),
        );
        assert!(out.stdout.is_empty() && out.failure.is_some());
    }
}

#[cfg(all(test, unix))]
mod env_secret_tests {
    use super::*;
    use crate::env_probe::{assert_clean, env_dumper, rerun_with_secrets};

    #[test]
    fn a_diagnostics_command_gets_no_lumen_secret() {
        if rerun_with_secrets(module_path!(), "a_diagnostics_command_gets_no_lumen_secret") {
            return;
        }
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-env", "editor");
        let program = env_dumper(&dir);
        let program = program.to_string_lossy();
        command_diagnostics(
            &Tools::unconfined(&dir),
            &program,
            &[],
            &dir,
            Duration::from_secs(30),
        );
        assert_clean(&dir);
    }
}
