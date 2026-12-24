//! Git-ignored files that removing a worktree would destroy. `git status` calls such a worktree
//! clean and `git worktree remove` deletes them without a word, so `.env` files and local
//! databases have to be found separately. Build output and tool caches are left out, and so are
//! files that are still identical in the main checkout.

use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};

use super::{GIT_GRACE, GIT_TIMEOUT, main_checkout};
use crate::error::WorkspaceError;
use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

/// Output of the listing; a longer one is an error, never a shorter list.
const MAX_LIST_BYTES: usize = 2 * 1024 * 1024;
/// Files and bytes compared with the main checkout per entry; more counts as different.
const MAX_COMPARE_FILES: usize = 200;
const MAX_COMPARE_BYTES: u64 = 16 * 1024 * 1024;

/// Folders that a build or a package manager recreates.
const CACHE_DIRS: &[&str] = &[
    ".build",
    ".cache",
    ".gradle",
    ".mypy_cache",
    ".next",
    ".nuxt",
    ".parcel-cache",
    ".pytest_cache",
    ".ruff_cache",
    ".svelte-kit",
    ".tox",
    ".turbo",
    ".venv",
    ".zig-cache",
    "DerivedData",
    "Pods",
    "__pycache__",
    "build",
    "coverage",
    "dist",
    "node_modules",
    "out",
    "target",
    "venv",
    "zig-out",
];

/// File endings of compiler output, editor leftovers and logs.
const CACHE_SUFFIXES: &[&str] = &[
    ".DS_Store",
    "Thumbs.db",
    ".class",
    ".log",
    ".o",
    ".pyc",
    ".pyo",
    ".swp",
    ".tsbuildinfo",
];

/// Ignored files and folders (ending in `/`) of the worktree at `path` that exist nowhere else.
/// Paths are relative to the worktree, sorted.
///
/// # Errors
///
/// Returns the reason when git cannot list them completely: the caller must then treat the
/// worktree as holding something.
pub fn ignored_losses(path: &Path) -> Result<Vec<String>, WorkspaceError> {
    let primary = main_checkout(path)?;
    let own = lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if own == primary {
        return Ok(Vec::new());
    }
    let text = list(path)?;
    let mut found: Vec<String> = text
        .split('\0')
        .filter_map(|entry| entry.strip_prefix("!! "))
        .filter(|name| !is_cache(name))
        .filter(|name| !is_link_outside(path, name))
        .filter(|name| !same_in(&path.join(name), &primary.join(name)))
        .map(str::to_owned)
        .collect();
    found.sort();
    Ok(found)
}

fn list(path: &Path) -> Result<String, WorkspaceError> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(path)
        .args([
            "status",
            "--porcelain",
            "-z",
            "--ignored=matching",
            "--untracked-files=all",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child =
        proc::spawn_group(&mut command).map_err(|error| format!("could not run git: {error}"))?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes: MAX_LIST_BYTES,
            grace: GIT_GRACE,
            timeout_grace: GIT_GRACE,
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status)
            if status.success() && !captured.stdout_truncated && !captured.incomplete =>
        {
            Ok(String::from_utf8_lossy(&captured.stdout).into_owned())
        }
        _ => Err(WorkspaceError::Message(
            "git could not list the ignored files".to_owned(),
        )),
    }
}

fn is_cache(name: &str) -> bool {
    let mut parts: Vec<&str> = name.split('/').collect();
    // The last piece is the file name, or empty after a folder's trailing slash.
    let file = parts.pop().unwrap_or_default();
    parts.iter().any(|part| CACHE_DIRS.contains(part))
        || (!file.is_empty() && CACHE_SUFFIXES.iter().any(|suffix| file.ends_with(suffix)))
}

/// A link that points out of the worktree: removing it destroys nothing.
fn is_link_outside(root: &Path, name: &str) -> bool {
    let entry = root.join(name.trim_end_matches('/'));
    if !fs::symlink_metadata(&entry).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return false;
    }
    match (
        lumen_common::paths::canonicalize(&entry),
        lumen_common::paths::canonicalize(root),
    ) {
        (Ok(target), Ok(root)) => !target.starts_with(root),
        _ => true,
    }
}

/// Whether everything under `ours` also exists, byte for byte, under `theirs`.
fn same_in(ours: &Path, theirs: &Path) -> bool {
    let mut files = 0;
    let mut bytes = 0;
    same_tree(ours, theirs, &mut files, &mut bytes)
}

fn same_tree(ours: &Path, theirs: &Path, files: &mut usize, bytes: &mut u64) -> bool {
    let (Ok(mine), Ok(other)) = (fs::symlink_metadata(ours), fs::symlink_metadata(theirs)) else {
        return false;
    };
    if mine.is_dir() {
        let Ok(entries) = fs::read_dir(ours) else {
            return false;
        };
        return other.is_dir()
            && entries.into_iter().all(|entry| {
                entry.is_ok_and(|entry| {
                    same_tree(&entry.path(), &theirs.join(entry.file_name()), files, bytes)
                })
            });
    }
    *files += 1;
    *bytes += mine.len();
    mine.is_file()
        && other.is_file()
        && mine.len() == other.len()
        && *files <= MAX_COMPARE_FILES
        && *bytes <= MAX_COMPARE_BYTES
        && same_bytes(ours, theirs)
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    let read = |path: &Path| {
        let mut buffer = Vec::new();
        fs::File::open(path)
            .and_then(|file| file.take(MAX_COMPARE_BYTES).read_to_end(&mut buffer))
            .map(|_| buffer)
    };
    matches!((read(a), read(b)), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=Ada", "-c", "user.email=ada@test.local"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .output()
            .expect("git runs");
        assert!(status.status.success(), "git {args:?}");
    }

    fn put(root: &Path, name: &str, body: &str) {
        let file = root.join(name);
        fs::create_dir_all(file.parent().expect("parent")).expect("folder");
        fs::write(file, body).expect("write");
    }

    #[test]
    fn lists_what_only_the_worktree_holds_and_leaves_out_caches() {
        let dir = crate::test_dir::TestDir::new("scan-ignored");
        let root = dir.join("repo");
        fs::create_dir_all(&root).expect("folder");
        git(&root, &["init", "-q", "-b", "main"]);
        put(
            &root,
            ".gitignore",
            ".env*\n*.db\nnode_modules/\ntarget/\n*.log\ndata/\n",
        );
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "first"]);
        put(&root, ".env.shared", "SAME=1\n");
        put(&root, ".env", "KEY=primary\n");
        let tree = dir.join("repo-feat");
        git(
            &root,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feat",
                &tree.to_string_lossy(),
            ],
        );
        put(&tree, ".env.shared", "SAME=1\n");
        put(&tree, ".env", "KEY=edited\n");
        put(&tree, "dev.db", "rows");
        put(&tree, "data/store.bin", "x");
        put(&tree, "node_modules/pkg/index.js", "x");
        put(&tree, "target/debug/app", "x");
        put(&tree, "run.log", "x");

        assert_eq!(
            ignored_losses(&tree).expect("listed"),
            [".env", "data/", "dev.db"]
        );
        assert!(ignored_losses(&root).expect("primary").is_empty());
        assert!(ignored_losses(&dir.join("nowhere")).is_err());
    }
}
