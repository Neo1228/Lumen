//! The git panels are written as POSIX scripts (quoting, `unset`, functions, `if`), which `cmd`
//! cannot run. Unix hands them to the user shell; Windows to the `sh` that ships with Git.

use std::path::Path;
use std::time::Duration;

/// Run `script` in `cwd`: `(exit code, stdout, stderr)`, with no exit code after a timeout.
pub fn run_posix_bounded(
    cwd: &Path,
    script: &str,
    timeout: Duration,
) -> Result<(Option<i32>, String, String), String> {
    #[cfg(not(windows))]
    {
        crate::native::run_user_shell_bounded(cwd, script, timeout)
    }
    #[cfg(windows)]
    {
        windows::run_with_git_sh(cwd, script, timeout)
    }
}

/// The `sh.exe` of the Git installation that `git` (`…\cmd\git.exe` or `…\mingw64\bin\git.exe`)
/// belongs to. `bin\sh.exe` comes first: it puts the MSYS tools on `PATH`.
#[cfg(any(windows, test))]
fn shell_beside(git: &Path) -> Option<std::path::PathBuf> {
    ["bin/sh.exe", "usr/bin/sh.exe"]
        .iter()
        .find_map(|relative| {
            git.ancestors()
                .skip(1)
                .map(|root| root.join(relative))
                .find(|sh| sh.is_file())
        })
}

#[cfg(windows)]
mod windows {
    use std::io::Write as _;
    use std::path::Path;
    use std::process::Stdio;
    use std::time::Duration;

    use lumen_common::proc::{CaptureLimits, WaitOutcome};

    /// Most bytes kept per stream; long histories and diffs must not be cut short.
    const OUTPUT_LIMIT: usize = 16 * 1024 * 1024;

    pub(super) fn run_with_git_sh(
        cwd: &Path,
        script: &str,
        timeout: Duration,
    ) -> Result<(Option<i32>, String, String), String> {
        let path = lumen_common::proc::login_env::var_os("PATH").unwrap_or_default();
        let sh = lumen_common::proc::find_on_path("git", &path)
            .and_then(|git| super::shell_beside(&git))
            .ok_or_else(|| "sh.exe of Git for Windows was not found on PATH".to_owned())?;
        let cwd = lumen_common::paths::canonicalize(cwd)
            .map_err(|err| format!("could not resolve cwd: {err}"))?;
        let mut command = lumen_common::proc::command(sh);
        command
            .arg("-s")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("TERM", "dumb")
            // Keep git arguments as written; MSYS would rewrite ones that look like Unix paths.
            .env("MSYS_NO_PATHCONV", "1")
            .env("MSYS2_ARG_CONV_EXCL", "*");
        let mut child = command
            .spawn()
            .map_err(|err| format!("could not start sh: {err}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            // The braces make `sh` parse the whole script before running any of it, so a
            // command that reads standard input cannot swallow the lines after it.
            if let Err(err) = write!(stdin, "{{\n{script}\n}} </dev/null\n") {
                lumen_common::proc::kill_tree(&mut child);
                let _ = child.wait();
                return Err(format!("could not send the script to sh: {err}"));
            }
        }
        let captured = lumen_common::proc::capture(
            &mut child,
            CaptureLimits {
                timeout,
                max_bytes: OUTPUT_LIMIT,
                grace: Duration::from_millis(700),
                timeout_grace: Duration::from_millis(500),
            },
        );
        let code = match captured.outcome {
            WaitOutcome::Exited(status) => status.code(),
            WaitOutcome::TimedOut => None,
            WaitOutcome::Failed(err) => return Err(format!("could not wait for sh: {err}")),
        };
        Ok((
            code,
            String::from_utf8_lossy(&captured.stdout).into_owned(),
            String::from_utf8_lossy(&captured.stderr).into_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_sh_is_found_from_either_git_location() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-git-sh", "layout");
        let sh = dir.join("bin").join("sh.exe");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(&sh, b"").unwrap();
        for git in ["cmd/git.exe", "mingw64/bin/git.exe"] {
            assert_eq!(shell_beside(&dir.join(git)), Some(sh.clone()), "{git}");
        }
    }
}
