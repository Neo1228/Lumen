//! Running git for worktrees, with a deadline and capped output.

use super::*;

pub(super) fn git(
    path: &Path,
    args: &[&str],
) -> Result<(Option<i32>, String, String), WorkspaceError> {
    run_git(proc::git_command(), path, args, Stdio::null())
}

/// [`git`] without hooks, for what changes worktrees and branches: creating and removing them
/// runs nothing the repository brought.
pub(super) fn quiet_git_ok(path: &Path, args: &[&str]) -> Result<String, WorkspaceError> {
    let (code, out, err) = run_git(proc::engine_git(), path, args, Stdio::null())?;
    if code == Some(0) {
        return Ok(out);
    }
    Err(WorkspaceError::Message(failure_reason(&err).to_owned()))
}

/// Git run for the engine itself, with `env` added: exit code, standard output and error.
pub(super) fn engine_output(
    path: &Path,
    env: &[(&str, &str)],
    args: &[&str],
    input: Stdio,
) -> Result<(Option<i32>, String, String), WorkspaceError> {
    let mut command = proc::engine_git();
    command
        .args([
            "-c",
            "core.splitIndex=false",
            "-c",
            "core.untrackedCache=false",
            // git looks for changes inside a submodule by running there, with whatever
            // settings that folder carries. A `.gitmodules` can say otherwise, so no
            // command is let at a gitlink's folder either.
            "-c",
            "diff.ignoreSubmodules=dirty",
            "-c",
            "submodule.recurse=false",
        ])
        .envs(env.iter().copied());
    run_git(command, path, args, input)
}

fn run_git(
    mut command: std::process::Command,
    path: &Path,
    args: &[&str],
    input: Stdio,
) -> Result<(Option<i32>, String, String), WorkspaceError> {
    command
        .arg("-C")
        .arg(path)
        .args(args)
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child =
        proc::spawn_group(&mut command).map_err(|error| format!("could not run git: {error}"))?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes: MAX_GIT_BYTES,
            grace: GIT_GRACE,
            timeout_grace: GIT_GRACE,
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) => Ok((
            status.code(),
            String::from_utf8_lossy(&captured.stdout).into_owned(),
            String::from_utf8_lossy(&captured.stderr).into_owned(),
        )),
        WaitOutcome::TimedOut => {
            Err(format!("git timed out after {}s", GIT_TIMEOUT.as_secs()).into())
        }
        WaitOutcome::Failed(error) => Err(format!("could not wait for git: {error}").into()),
    }
}

/// Fetch `base` from its remote for the user and name the ref to branch from.
///
/// # Errors
///
/// Returns git's reason when there is no remote or the fetch fails.
pub fn fetch_base(root: &Path, base: &str) -> Result<String, WorkspaceError> {
    fetch_base_with(root, base, git_ok)
}
