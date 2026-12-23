//! Bounded `git` subprocess plumbing shared by the worktree commands.

use crate::error::CliError;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

use super::git_failed;

const GIT_TIMEOUT: Duration = Duration::from_secs(30);
const GIT_OUTPUT_CAP: usize = 4 * 1024 * 1024;
/// How long to wait for a pipe reader once `git` exited or was killed.
const PIPE_GRACE: Duration = Duration::from_millis(250);

/// Run `git -C <cwd> <args>` with a deadline and an output cap; stdout on success.
pub(super) fn run_git(cwd: &Path, args: &[&str]) -> Result<String, CliError> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(cwd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = proc::spawn_group(&mut command)
        .map_err(|err| git_failed(format!("could not run git: {err}")))?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes: GIT_OUTPUT_CAP,
            grace: PIPE_GRACE,
            timeout_grace: PIPE_GRACE,
        },
    );
    let status = match captured.outcome {
        WaitOutcome::Exited(status) => status,
        WaitOutcome::TimedOut => {
            return Err(git_failed(format!(
                "git {} timed out after {}s",
                args.join(" "),
                GIT_TIMEOUT.as_secs()
            )));
        }
        WaitOutcome::Failed(err) => {
            return Err(git_failed(format!("could not wait for git: {err}")));
        }
    };
    if captured.stdout_truncated || captured.stderr_truncated {
        return Err(git_failed(format!(
            "git output exceeded {} MiB",
            GIT_OUTPUT_CAP / (1024 * 1024)
        )));
    }
    if !status.success() {
        let stderr = String::from_utf8_lossy(&captured.stderr);
        let message = stderr.trim();
        return Err(git_failed(if message.is_empty() {
            format!("git {} failed", args.join(" "))
        } else {
            message.to_owned()
        }));
    }
    Ok(String::from_utf8_lossy(&captured.stdout).into_owned())
}

/// Fail unless `repo` is the top level of a git work tree.
pub(super) fn ensure_repo_root(repo: &Path) -> Result<(), CliError> {
    let top = run_git(repo, lumen_core::git::REV_PARSE_TOPLEVEL)?;
    let top_path = lumen_core::paths::canonicalize(top.trim())
        .map_err(|err| git_failed(format!("could not resolve repo root: {err}")))?;
    let given = lumen_core::paths::canonicalize(repo)
        .map_err(|err| git_failed(format!("could not resolve repo path: {err}")))?;
    if top_path != given {
        return Err(git_failed(format!(
            "{} is not a git repository root",
            repo.display()
        )));
    }
    Ok(())
}
