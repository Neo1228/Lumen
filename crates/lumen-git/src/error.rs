//! Git command strings, errors and the bounded shell run.

use std::path::Path;
use std::time::Duration;

use lumen_common::proc::{GitUse, git_guard_exports, guarded_args, run_posix_bounded, shell_word};
use lumen_common::secrets::scan::Leak;

/// The words of `git <args>`, to show; [`run_git_in`] runs them.
pub fn git_command(args: &[&str]) -> String {
    let mut parts = vec!["git".to_owned()];
    parts.extend(args.iter().map(|arg| shell_word(arg)));
    parts.join(" ")
}

/// `git <args>` in `cwd` for a shell, guarded as [`git_in`](lumen_common::proc::git_in) says.
pub(crate) fn guarded_line(cwd: &Path, args: &[&str]) -> String {
    let args = guarded_args(args);
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut line = git_guard_exports(cwd, GitUse::of(&words));
    line.push_str(&git_command(&words));
    line
}

/// Why a git or shell command run for the workspace produced no output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// The secret scan stopped a commit or push.
    Secrets(Box<Blocked>),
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
            Self::Secrets(blocked) => {
                let list: Vec<String> = blocked.leaks.iter().map(Leak::label).collect();
                f.write_str(&lumen_i18n::tr_with(
                    "git.secrets.blocked",
                    &[("list", &list.join(", "))],
                ))
            }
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

/// Certain findings that stopped an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    /// The push gate stopped, not the commit gate.
    pub push: bool,
    pub leaks: Vec<Leak>,
    /// Index of the stopped step in a multi-step operation.
    pub step: usize,
}

/// What git said, with a refusal of Lumen's guard as the sentence it stands for.
pub(crate) fn said(text: &str) -> String {
    if text.contains(lumen_common::proc::REFUSAL) {
        lumen_i18n::error_text::localize(text)
    } else {
        text.to_owned()
    }
}

/// Run a shell command in `cwd`; stdout and stderr are merged, a failure is the output.
/// The git commands in it are guarded as an action.
pub fn run_shell_in(cwd: &Path, command: &str, timeout: Duration) -> Result<String, GitError> {
    let command = git_guard_exports(cwd, GitUse::Act) + command;
    run_merged(cwd, &command, timeout)
}

/// What a shell `script` of git commands that only look prints in `cwd`; empty when it cannot run.
pub fn run_reads_in(cwd: &Path, script: &str, timeout: Duration) -> String {
    let script = git_guard_exports(cwd, GitUse::Read) + script;
    run_posix_bounded(cwd, &script, timeout)
        .map(|(_, stdout, _)| stdout)
        .unwrap_or_default()
}

/// [`run_shell_in`] for `git <args>`.
pub fn run_git_in(cwd: &Path, args: &[&str], timeout: Duration) -> Result<String, GitError> {
    run_merged(cwd, &guarded_line(cwd, args), timeout)
}

fn run_merged(cwd: &Path, command: &str, timeout: Duration) -> Result<String, GitError> {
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
            said(&combined)
        }));
    }
    Ok(combined)
}
