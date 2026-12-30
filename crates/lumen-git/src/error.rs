//! Git command strings, errors and the bounded shell run.

use std::path::Path;
use std::time::Duration;

use lumen_common::proc::{run_posix_bounded, shell_word};

pub fn git_command(args: &[&str]) -> String {
    let mut parts = vec!["git".to_owned()];
    parts.extend(args.iter().map(|arg| shell_word(arg)));
    parts.join(" ")
}

/// Why a git or shell command run for the workspace produced no output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// The shell itself could not be started.
    Shell(String),
    /// The command exited non-zero or timed out; the message is its output or exit reason.
    Command(String),
    /// A multi-step operation names the step that failed.
    Step(&'static str, Box<GitError>),
    /// A local file read or write in a git helper failed.
    Local(String),
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Shell(message) | Self::Command(message) | Self::Local(message) => {
                f.write_str(message)
            }
            Self::Step(label, cause) => f.write_str(&lumen_i18n::tr_with(
                "korean.msg.failed",
                &[("label", &lumen_i18n::tr_source(label)), ("cause", cause)],
            )),
        }
    }
}

impl std::error::Error for GitError {}

/// Run a shell command in `cwd`; stdout and stderr are merged, a failure is the output.
pub fn run_shell_in(cwd: &Path, command: &str, timeout: Duration) -> Result<String, GitError> {
    let (code, stdout, stderr) =
        run_posix_bounded(cwd, command, timeout).map_err(GitError::Shell)?;
    let mut combined = String::new();
    if !stdout.trim().is_empty() {
        combined.push_str(stdout.trim_end());
    }
    if !stderr.trim().is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(stderr.trim_end());
    }
    if code != Some(0) {
        return Err(GitError::Command(if combined.trim().is_empty() {
            format!(
                "exit {}",
                code.map(|c| c.to_string())
                    .unwrap_or_else(|| "timeout".into())
            )
        } else {
            combined
        }));
    }
    Ok(combined)
}
