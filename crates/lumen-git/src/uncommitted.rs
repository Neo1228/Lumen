//! The uncommitted changes of a repository as one text, for a reviewer to read.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use lumen_common::proc::{CaptureLimits, WaitOutcome, engine_git, run_git_bounded};

const TIMEOUT: Duration = Duration::from_secs(60);

/// Run git in `dir` with what a repository's configuration may start turned off, reading at
/// most `max_bytes`. The flag says the output was cut.
fn git(dir: &Path, args: &[&str], max_bytes: usize) -> Result<(String, bool), String> {
    let mut command = engine_git();
    command
        .args(args)
        // No index write, so no `post-index-change` hook and no lock in the user's way.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .current_dir(dir);
    let limits = CaptureLimits {
        timeout: TIMEOUT,
        max_bytes,
        grace: Duration::from_secs(2),
        timeout_grace: Duration::from_secs(1),
    };
    let out = run_git_bounded(&mut command, Stdio::null(), limits, || false)
        .map_err(|err| err.to_string())?;
    if !matches!(out.outcome, WaitOutcome::Exited(status) if status.success()) {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.stdout_truncated,
    ))
}

/// The repository root of `cwd`, and its diff against `HEAD` followed by the names of its
/// untracked files. Each git command is read up to `max_bytes`.
///
/// # Errors
///
/// What git said when `cwd` is no repository, has no commit or git failed.
pub fn uncommitted(cwd: &Path, max_bytes: usize) -> Result<(PathBuf, String), String> {
    let root = PathBuf::from(
        git(cwd, &["rev-parse", "--show-toplevel"], max_bytes)?
            .0
            .trim(),
    );
    // No external diff or text converter: those are programs the repository configures.
    let args = ["diff", "--no-ext-diff", "--no-textconv", "HEAD"];
    let (mut diff, cut) = git(&root, &args, max_bytes)?;
    if cut {
        diff.push_str("\n[diff cut; read the files for the rest]");
    }
    // `-z`: names come as they are, not quoted or split at a line break.
    let args = ["ls-files", "--others", "--exclude-standard", "-z"];
    let (untracked, _) = git(&root, &args, max_bytes)?;
    let mut names = untracked.split_terminator('\0').take(200).peekable();
    if names.peek().is_some() {
        diff.push_str("\nNew untracked files (read them):\n");
        for name in names {
            // One name per line: a control character is spelled out.
            if name.contains(char::is_control) {
                diff.push_str(&format!("{name:?}\n"));
            } else {
                diff.push_str(name);
                diff.push('\n');
            }
        }
    }
    Ok((root, diff))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::{TestDir, git as run, rerun_with_env};

    #[test]
    fn untracked_names_survive_quotes_line_breaks_and_hangul() {
        let dir = TestDir::with_prefix("lumen-git", "untracked-names");
        run(&dir, &["init", "-q"]);
        run(&dir, &["commit", "-q", "--allow-empty", "-m", "one"]);
        // Windows allows neither quotes nor line breaks in a file name.
        #[cfg(unix)]
        let names = ["회의록.md", "a \"b\".md", "two\nlines"];
        #[cfg(not(unix))]
        let names = ["회의록.md"];
        for name in names {
            std::fs::write(dir.join(name), "x").expect("writable");
        }
        let (_, text) = uncommitted(&dir, 4096).expect("read");
        #[cfg(unix)]
        let listed = ["\n회의록.md\n", "\na \"b\".md\n", "\n\"two\\nlines\"\n"];
        #[cfg(not(unix))]
        let listed = ["\n회의록.md\n"];
        for shown in listed {
            assert!(text.contains(shown), "{shown:?} in {text:?}");
        }
    }

    #[test]
    fn an_ambient_git_dir_does_not_move_the_command_to_another_repository() {
        let dir = TestDir::with_prefix("lumen-git-dir", "ambient");
        let (here, other) = (dir.join("here"), dir.join("other"));
        for repo in [&here, &other] {
            std::fs::create_dir_all(repo).expect("folder");
            run(repo, &["init", "-q"]);
            run(
                repo,
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@host.invalid",
                    "commit",
                    "-q",
                    "--allow-empty",
                    "-m",
                    "one",
                ],
            );
        }
        std::fs::write(here.join("only-here"), "x").expect("file");
        let ambient = other.join(".git");
        if rerun_with_env(
            module_path!(),
            "an_ambient_git_dir_does_not_move_the_command_to_another_repository",
            &[
                ("GIT_DIR", ambient.as_os_str()),
                ("GIT_WORK_TREE", other.as_os_str()),
                ("LUMEN_TEST_HERE", here.as_os_str()),
            ],
        ) {
            return;
        }
        let here = PathBuf::from(
            lumen_common::proc::login_env::var_os("LUMEN_TEST_HERE").expect("folder"),
        );
        let (root, diff) = uncommitted(&here, 4096).expect("read");
        assert_eq!(
            lumen_common::paths::canonicalize(root).expect("root"),
            lumen_common::paths::canonicalize(&here).expect("here"),
        );
        assert!(diff.contains("only-here"), "{diff}");
    }
}
