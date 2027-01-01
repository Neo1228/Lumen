//! Running git for worktrees, with a deadline and capped output.

use std::cell::RefCell;

use super::*;

/// Longest a command that writes a tree runs: a checkout of a large repository, or one that
/// downloads its large files, takes minutes. The caller can cancel it sooner.
const WRITE_TIMEOUT: Duration = Duration::from_secs(60 * 60);

type Cancel = Box<dyn Fn() -> bool>;

thread_local! {
    static CANCEL: RefCell<Option<Cancel>> = const { RefCell::new(None) };
}

/// Run `work`, ending the git commands of this thread that write a tree once `cancel` says so.
pub fn cancellable<T>(cancel: impl Fn() -> bool + 'static, work: impl FnOnce() -> T) -> T {
    let before = CANCEL.replace(Some(Box::new(cancel)));
    let done = work();
    CANCEL.set(before);
    done
}

/// Run `work` out of reach of a cancellation: what it cleans up has to be cleaned up.
pub(super) fn uncancelled<T>(work: impl FnOnce() -> T) -> T {
    let before = CANCEL.take();
    let done = work();
    CANCEL.set(before);
    done
}

/// Whether the command changes files or waits for the network, so that its time depends on
/// the size of the repository.
fn takes_long(args: &[&str]) -> bool {
    match args {
        ["worktree", verb, ..] => matches!(*verb, "add" | "remove"),
        ["apply", rest @ ..] => !rest.contains(&"--check"),
        [verb, ..] => matches!(
            *verb,
            "add" | "merge" | "checkout" | "sparse-checkout" | "fetch"
        ),
        [] => false,
    }
}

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
    command.arg("-C").arg(path).args(args);
    if matches!(args, ["worktree", "add", ..]) {
        // Its refusals are told apart by their words.
        command.env("LC_ALL", "C");
    }
    let limit = if takes_long(args) {
        WRITE_TIMEOUT
    } else {
        GIT_TIMEOUT
    };
    let long = limit == WRITE_TIMEOUT;
    let limits = CaptureLimits {
        timeout: limit,
        max_bytes: MAX_GIT_BYTES,
        grace: GIT_GRACE,
        timeout_grace: GIT_GRACE,
    };
    let captured = proc::run_git_bounded(&mut command, input, limits, || {
        long && CANCEL.with_borrow(|cancel| cancel.as_ref().is_some_and(|c| c()))
    })
    .map_err(|error| format!("could not run git: {error}"))?;
    match captured.outcome {
        WaitOutcome::Exited(status) => Ok((
            status.code(),
            String::from_utf8_lossy(&captured.stdout).into_owned(),
            String::from_utf8_lossy(&captured.stderr).into_owned(),
        )),
        WaitOutcome::TimedOut => Err("git was cancelled or did not finish in time"
            .to_owned()
            .into()),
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

/// Run `add`, which makes the worktree `dest` on `branch`; when it fails or is cancelled, take
/// back what it made and nothing that was there before.
pub(super) fn all_or_nothing(
    root: &Path,
    dest: &Path,
    branch: &str,
    run: GitOk,
    add: impl FnOnce() -> Result<(), WorkspaceError>,
) -> Result<(), WorkspaceError> {
    let reference = format!("refs/heads/{branch}");
    let branch_before = git_ok(root, &["rev-parse", "--verify", "--quiet", &reference]).is_ok();
    // A folder with something in it, a link that leads nowhere, or a registration, is
    // someone's: `add` refuses all three.
    let empty_before = fs::read_dir(dest).map(|mut entries| entries.next().is_none());
    // Git names a worktree by its real path, and that is what is removed: a link at `dest`
    // stays.
    let real = real_path(dest);
    let dangling =
        fs::symlink_metadata(dest).is_ok_and(|there| there.is_symlink()) && !dest.exists();
    let registered = list(root)?.iter().any(|entry| entry.path == real);
    let theirs = registered || dangling || matches!(empty_before, Ok(false));
    add().map_err(|error| {
        let left = uncancelled(|| {
            let mut left = Vec::new();
            let folder = real.to_string_lossy().into_owned();
            // Refused because it is there: another process made it since the look above.
            let refused = exists_already(&error);
            if !theirs && !refused {
                let registered =
                    || list(root).is_ok_and(|all| all.iter().any(|entry| entry.path == real));
                // Twice: git locks a worktree while it is being made.
                let remove = ["worktree", "remove", "-f", "-f", folder.as_str()];
                let _ = run(root, &remove);
                let _ = fs::remove_dir_all(&real);
                // Stopped before the folder had its link to the repository, git refuses to
                // remove what it cannot check. With the folder gone it only forgets it.
                if registered() {
                    let _ = run(root, &remove);
                }
                if empty_before.is_ok() {
                    let _ = fs::create_dir(&real);
                } else if fs::symlink_metadata(&real).is_ok() {
                    left.push(folder.clone());
                }
                if registered() {
                    left.push(format!("git worktree {folder}"));
                }
            }
            // Git makes the branch before it looks at the folder, so only a refusal of the
            // branch itself says that the branch is someone else's.
            if !branch_before && !branch_exists_already(&error) {
                let _ = run(root, &["branch", "-D", branch]);
                if git_ok(root, &["rev-parse", "--verify", "--quiet", &reference]).is_ok() {
                    left.push(format!("branch {branch}"));
                }
            }
            left
        });
        if left.is_empty() {
            error
        } else {
            WorkspaceError::NotRemoved {
                reason: error.to_string(),
                left,
            }
        }
    })
}

/// `path` with the links on the way resolved, also when nothing is there yet.
fn real_path(path: &Path) -> PathBuf {
    if let Ok(real) = lumen_common::paths::canonicalize(path) {
        return real;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => lumen_common::paths::canonicalize(parent)
            .map_or_else(|_| path.to_path_buf(), |parent| parent.join(name)),
        _ => path.to_path_buf(),
    }
}

fn branch_exists_already(error: &WorkspaceError) -> bool {
    let said = error.to_string();
    said.contains("a branch named ") && said.contains("' already exists")
}

/// Git's refusal of a folder or a branch that is there already.
fn exists_already(error: &WorkspaceError) -> bool {
    let said = error.to_string();
    said.contains("' already exists") || said.contains("already registered worktree")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::{TestDir, git as run, rerun_with_env};
    #[test]
    fn a_worktree_stopped_before_its_folder_was_linked_is_taken_back() {
        let dir = TestDir::with_prefix("lumen-worktree", "half-made");
        let repo = dir.join("repo");
        fs::create_dir_all(&repo).expect("folder");
        lumen_common::testutil::init_repo(&repo);
        run(&repo, &["commit", "-q", "--allow-empty", "-m", "one"]);
        // As git names them.
        let repo = lumen_common::paths::canonicalize(&repo).expect("repo");
        let dest = repo.parent().expect("parent").join("dest");
        // As git leaves it when it is killed early: registered and locked, the folder there
        // and not yet linked.
        let half_made = || {
            let folder = dest.to_string_lossy().into_owned();
            quiet_git_ok(&repo, &["worktree", "add", "-b", "made", &folder])?;
            fs::write(repo.join(".git/worktrees/dest/locked"), "initializing").expect("lock");
            fs::remove_file(dest.join(".git")).expect("link");
            Err(WorkspaceError::Message("stopped".to_owned()))
        };
        let stopped = all_or_nothing(&repo, &dest, "made", quiet_git_ok, half_made);
        let said = stopped.expect_err("stopped").to_string();
        assert_eq!(said, "stopped", "something was left");
        assert!(!dest.exists());
        let listed = list(&repo).expect("list");
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert!(
            git_ok(
                &repo,
                &["rev-parse", "--verify", "--quiet", "refs/heads/made"]
            )
            .is_err()
        );
    }

    fn repo_in(dir: &TestDir) -> PathBuf {
        let repo = dir.join("repo");
        fs::create_dir_all(&repo).expect("folder");
        lumen_common::testutil::init_repo(&repo);
        run(&repo, &["commit", "-q", "--allow-empty", "-m", "one"]);
        lumen_common::paths::canonicalize(&repo).expect("repo")
    }

    /// Git names a worktree by its real path, whatever way the folder was asked for.
    #[cfg(unix)]
    #[test]
    fn a_half_made_worktree_behind_a_symlinked_folder_is_taken_back() {
        let dir = TestDir::with_prefix("lumen-worktree", "linked");
        let repo = repo_in(&dir);
        fs::create_dir_all(dir.join("real")).expect("folder");
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).expect("link");
        let dest = dir.join("link").join("dest");
        let half_made = || {
            let folder = dest.to_string_lossy().into_owned();
            quiet_git_ok(&repo, &["worktree", "add", "-b", "made", &folder])?;
            fs::write(repo.join(".git/worktrees/dest/locked"), "initializing").expect("lock");
            fs::remove_file(dest.join(".git")).expect("link");
            Err(WorkspaceError::Message("stopped".to_owned()))
        };
        let said = all_or_nothing(&repo, &dest, "made", quiet_git_ok, half_made)
            .expect_err("stopped")
            .to_string();
        assert_eq!(said, "stopped", "something was left");
        assert!(!dir.join("real/dest").exists());
        let listed = list(&repo).expect("list");
        assert_eq!(listed.len(), 1, "{listed:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_the_destination_stays_when_git_fails() {
        let dir = TestDir::with_prefix("lumen-worktree", "link-at-dest");
        let repo = repo_in(&dir);
        fs::create_dir_all(dir.join("empty")).expect("folder");
        for target in ["missing", "empty"] {
            let dest = dir.join(format!("to-{target}"));
            std::os::unix::fs::symlink(dir.join(target), &dest).expect("link");
            let failed = || Err(WorkspaceError::Message("stopped".to_owned()));
            all_or_nothing(&repo, &dest, "made", quiet_git_ok, failed).expect_err("stopped");
            assert_eq!(
                fs::read_link(&dest).ok(),
                Some(dir.join(target)),
                "{target}"
            );
        }
        assert!(dir.join("empty").is_dir());
    }

    /// Git makes the `-b` branch before it looks at the folder.
    #[test]
    fn a_refused_folder_leaves_no_new_branch() {
        let dir = TestDir::with_prefix("lumen-worktree", "refused");
        let repo = repo_in(&dir);
        let dest = repo.parent().expect("parent").join("dest");
        let folder = dest.to_string_lossy().into_owned();
        // Registered, and its folder deleted by hand.
        run(&repo, &["worktree", "add", "-q", "-b", "gone", &folder]);
        fs::remove_dir_all(&dest).expect("by hand");
        let add = || quiet_git_ok(&repo, &["worktree", "add", "-b", "made", &folder]).map(drop);
        all_or_nothing(&repo, &dest, "made", quiet_git_ok, add).expect_err("refused");
        let made = quiet_git_ok(
            &repo,
            &["rev-parse", "--verify", "--quiet", "refs/heads/made"],
        );
        assert!(made.is_err(), "the branch stayed");
    }

    #[test]
    fn a_folder_another_process_made_meanwhile_is_not_deleted() {
        let dir = TestDir::with_prefix("lumen-worktree", "raced");
        let repo = repo_in(&dir);
        let dest = repo.parent().expect("parent").join("dest");
        let raced = || {
            fs::create_dir_all(&dest).expect("their folder");
            fs::write(dest.join("theirs.txt"), "keep").expect("their file");
            let folder = dest.to_string_lossy().into_owned();
            quiet_git_ok(&repo, &["worktree", "add", "-b", "made", &folder]).map(drop)
        };
        all_or_nothing(&repo, &dest, "made", quiet_git_ok, raced).expect_err("refused");
        let made = quiet_git_ok(
            &repo,
            &["rev-parse", "--verify", "--quiet", "refs/heads/made"],
        );
        assert!(made.is_err(), "the branch stayed");
        assert_eq!(
            fs::read_to_string(dest.join("theirs.txt")).ok().as_deref(),
            Some("keep")
        );
    }

    #[test]
    fn an_ambient_git_dir_does_not_move_the_command_to_another_repository() {
        let dir = TestDir::with_prefix("lumen-git-dir", "ambient");
        let (here, other) = (dir.join("here"), dir.join("other"));
        for repo in [&here, &other] {
            fs::create_dir_all(repo).expect("folder");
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
        fs::write(here.join("only-here"), "x").expect("file");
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
        let here = PathBuf::from(proc::login_env::var_os("LUMEN_TEST_HERE").expect("folder"));
        let (_, out, _) = git(&here, &["status", "--porcelain"]).expect("git");
        assert_eq!(out, "?? only-here\n");
    }
}
