//! Which worktrees of a repository are changing the same files, and whether their commits
//! would already conflict, so parallel work is caught before it is merged.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Most worktrees compared in one pass.
const MAX_WORKTREES: usize = 24;
/// Most changed files remembered per worktree.
const MAX_FILES: usize = 2_000;
/// Most shared files reported per pair.
pub const MAX_SHARED_FILES: usize = 20;

/// Another worktree touching the same files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overlap {
    /// The other worktree.
    pub with: PathBuf,
    /// Files both changed against the base branch (at most [`MAX_SHARED_FILES`]).
    pub files: Vec<String>,
    /// Merging the two branches' commits would conflict.
    pub conflicts: bool,
}

/// Exit code and stdout of `git -C path args`; `None` when git cannot run.
fn git(path: &Path, args: &[&str]) -> Option<(Option<i32>, String)> {
    let mut command = Command::new("git");
    lumen_core::git::clear_location_env(&mut command);
    let output = command
        .arg("-C")
        .arg(path)
        .args(["-c", "core.quotepath=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some((
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    ))
}

fn ok(path: &Path, args: &[&str]) -> Option<String> {
    git(path, args).and_then(|(code, out)| (code == Some(0)).then_some(out))
}

/// Files the worktree at `path` changed since it left `base`: committed, uncommitted and
/// untracked.
#[must_use]
pub fn changed_files(path: &Path, base: &str) -> BTreeSet<String> {
    let mut files = BTreeSet::new();
    let fork = ok(path, &["merge-base", base, "HEAD"]).unwrap_or_else(|| "HEAD".to_owned());
    let fork = fork.trim();
    for args in [
        &["diff", "--name-only", "--no-renames", fork, "--"][..],
        &["ls-files", "--others", "--exclude-standard"][..],
    ] {
        if let Some(text) = ok(path, args) {
            files.extend(
                text.lines()
                    .filter(|line| !line.is_empty())
                    .take(MAX_FILES)
                    .map(str::to_owned),
            );
        }
    }
    files
}

/// Whether merging the commits of `b` into `a` would conflict (needs git 2.38 or newer;
/// older versions report no conflict).
fn would_conflict(repo: &Path, a: &str, b: &str) -> bool {
    git(repo, &["merge-tree", "--write-tree", "--no-messages", a, b])
        .is_some_and(|(code, _)| code == Some(1))
}

/// For every worktree in `paths` that shares changed files with another one, what it shares.
#[must_use]
pub fn overlaps(paths: &[PathBuf], base: &str) -> BTreeMap<PathBuf, Vec<Overlap>> {
    let mut out: BTreeMap<PathBuf, Vec<Overlap>> = BTreeMap::new();
    let changed: Vec<(&PathBuf, BTreeSet<String>, String)> = paths
        .iter()
        .take(MAX_WORKTREES)
        .filter_map(|path| {
            let files = changed_files(path, base);
            if files.is_empty() {
                return None;
            }
            let head = ok(path, &["rev-parse", "HEAD"])?.trim().to_owned();
            Some((path, files, head))
        })
        .collect();
    for (index, (a, a_files, a_head)) in changed.iter().enumerate() {
        for (b, b_files, b_head) in &changed[index + 1..] {
            let files: Vec<String> = a_files
                .intersection(b_files)
                .take(MAX_SHARED_FILES)
                .cloned()
                .collect();
            if files.is_empty() {
                continue;
            }
            let conflicts = would_conflict(a, a_head, b_head);
            for (from, with) in [(a, b), (b, a)] {
                out.entry((*from).clone()).or_default().push(Overlap {
                    with: (*with).clone(),
                    files: files.clone(),
                    conflicts,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;
    use std::fs;

    fn run(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=Ada", "-c", "user.email=ada@test.local"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        assert!(status.is_ok_and(|s| s.success()), "git {args:?}");
    }

    fn write(dir: &Path, name: &str, text: &str) {
        assert!(fs::write(dir.join(name), text).is_ok());
    }

    #[test]
    fn worktrees_touching_one_file_are_reported_to_each_other() {
        let tmp = TestDir::new("overlap");
        let main = tmp.join("repo");
        assert!(fs::create_dir_all(&main).is_ok());
        run(&main, &["init", "-q", "-b", "main"]);
        write(&main, "shared.txt", "one\n");
        write(&main, "other.txt", "one\n");
        run(&main, &["add", "."]);
        run(&main, &["commit", "-qm", "init"]);
        let paths: Vec<PathBuf> = ["a", "b", "c"]
            .iter()
            .map(|name| {
                let path = tmp.join(name);
                let text = path.to_string_lossy().into_owned();
                run(&main, &["worktree", "add", "-q", "-b", name, &text]);
                path
            })
            .collect();
        write(&paths[0], "shared.txt", "from a\n");
        run(&paths[0], &["commit", "-qam", "a"]);
        write(&paths[1], "shared.txt", "from b\n");
        run(&paths[1], &["commit", "-qam", "b"]);
        write(&paths[2], "fresh.txt", "untracked\n");

        let found = overlaps(&paths, "main");
        let a = &found[&paths[0]];
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].with, paths[1]);
        assert_eq!(a[0].files, ["shared.txt"]);
        assert!(!found.contains_key(&paths[2]));
        // Both branches rewrote the same line; merge-tree sees it on git 2.38 and newer.
        let modern = git(&main, &["merge-tree", "--write-tree", "main", "main"])
            .is_some_and(|(code, _)| code == Some(0));
        assert_eq!(a[0].conflicts, modern);
    }
}
