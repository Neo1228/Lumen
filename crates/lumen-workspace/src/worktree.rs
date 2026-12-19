//! Git worktree conventions shared by the desktop app (`/worktree new`) and `lumen worktree`:
//! where a new worktree lives, which branch names are accepted and which untracked files
//! (`.worktreeinclude`) are copied into it.

use std::fs;
use std::path::{Path, PathBuf};

/// Longest accepted branch name, in bytes.
const MAX_BRANCH_BYTES: usize = 200;
/// Most files one `.worktreeinclude` run copies.
const MAX_COPIED_FILES: usize = 500;
/// Most lines of `.worktreeinclude` that are read.
const MAX_INCLUDE_LINES: usize = 200;

/// Where the worktree `name` of the repository at `root` goes: next to the repository, as
/// `<repo>-<name>`, so the main checkout never sees it as untracked content.
pub fn sibling_destination(root: &Path, name: &str) -> Option<PathBuf> {
    let repo_name = root.file_name()?.to_str()?;
    Some(
        root.parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!("{repo_name}-{name}")),
    )
}

/// `Ok` when `branch` is a name git accepts for a new branch and cannot be mistaken for an
/// option or a revision expression; otherwise the reason as a short sentence.
///
/// # Errors
///
/// Returns the first violated rule (see the messages for the list).
pub fn validate_branch_name(branch: &str) -> Result<(), &'static str> {
    if branch.is_empty() || branch.len() > MAX_BRANCH_BYTES {
        return Err("branch name is empty or too long");
    }
    if branch.starts_with('-') {
        return Err("branch name must not start with '-'");
    }
    if branch
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err("branch name must not contain whitespace or control characters");
    }
    if branch.chars().any(|ch| "~^:?*[\\".contains(ch)) {
        return Err("branch name must not contain any of ~ ^ : ? * [ \\");
    }
    if branch.contains("..") || branch.contains("@{") || branch.contains("//") || branch == "@" {
        return Err("branch name is not a valid git ref");
    }
    if branch.starts_with('/')
        || branch.ends_with('/')
        || branch.ends_with('.')
        || branch.ends_with(".lock")
        || branch.split('/').any(|part| part.starts_with('.'))
    {
        return Err("branch name is not a valid git ref");
    }
    Ok(())
}

/// Copy the files and directories listed in `<root>/.worktreeinclude` into `dest`: relative
/// paths only, symlinks and `.git`/`target`/`node_modules` skipped, 500 files at most.
pub fn copy_includes(root: &Path, dest: &Path) {
    let Ok(text) = fs::read_to_string(root.join(lumen_core::paths::WORKTREE_INCLUDE_FILE)) else {
        return;
    };
    let mut copied = 0usize;
    for raw in text.lines().take(MAX_INCLUDE_LINES) {
        if copied >= MAX_COPIED_FILES {
            break;
        }
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let path = Path::new(line);
        if path.is_absolute()
            || path
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            continue;
        }
        let src = root.join(path);
        // Every component, not just the last: `link/secret` with `link -> ~/.ssh` is not inside the repo.
        if has_symlink_component(root, path) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&src) else {
            continue;
        };
        let dst = dest.join(path);
        if meta.is_file() {
            if dst.exists() {
                continue;
            }
            if let Some(parent) = dst.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::copy(&src, &dst).is_ok() {
                copied += 1;
            }
        } else if meta.is_dir() {
            // The directory itself must exist before its direct children can be copied.
            let _ = fs::create_dir_all(&dst);
            copy_tree_bounded(&src, &dst, &mut copied);
        }
    }
}

/// Copy repository files matched by the include globs of `.lumen/repo.json` into `dest`.
/// Symlinks, `.git`, `target` and `node_modules` are skipped, existing files are never
/// overwritten, and at most 500 files are copied.
pub fn copy_globs(root: &Path, dest: &Path, patterns: &[String]) {
    if patterns.is_empty() || !root.is_dir() || !dest.is_dir() {
        return;
    }
    let mut copied = 0usize;
    copy_glob_dir(root, root, dest, patterns, &mut copied, 0);
}

fn copy_glob_dir(
    root: &Path,
    dir: &Path,
    dest: &Path,
    patterns: &[String],
    copied: &mut usize,
    depth: usize,
) {
    if *copied >= MAX_COPIED_FILES || depth > 24 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *copied >= MAX_COPIED_FILES {
            break;
        }
        let name = entry.file_name();
        if name == ".git" || name == "target" || name == "node_modules" {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            copy_glob_dir(root, &path, dest, patterns, copied, depth + 1);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let relative_text = relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        if !crate::search::glob::matches_any(patterns, &relative_text) {
            continue;
        }
        let target = dest.join(relative);
        if target.exists() || has_symlink_component(dest, relative) {
            continue;
        }
        if let Some(parent) = target.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::copy(&path, &target).is_ok() {
            *copied += 1;
        }
    }
}

/// Is any directory on the way from `root` to `root/relative` (or the entry itself) a symbolic link?
fn has_symlink_component(root: &Path, relative: &Path) -> bool {
    let mut current = root.to_path_buf();
    for part in relative.components() {
        current.push(part);
        if fs::symlink_metadata(&current).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return true;
        }
    }
    false
}

fn copy_tree_bounded(src: &Path, dst: &Path, copied: &mut usize) {
    if *copied >= MAX_COPIED_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        if *copied >= MAX_COPIED_FILES {
            break;
        }
        let name = entry.file_name();
        if name == ".git" || name == "target" || name == "node_modules" {
            continue;
        }
        let sp = entry.path();
        let dp = dst.join(&name);
        let Ok(meta) = fs::symlink_metadata(&sp) else {
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let _ = fs::create_dir_all(&dp);
            copy_tree_bounded(&sp, &dp, copied);
        } else if meta.is_file() && !dp.exists() && fs::copy(&sp, &dp).is_ok() {
            *copied += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    #[test]
    fn destination_is_a_sibling_of_the_repository() {
        assert_eq!(
            sibling_destination(Path::new("/work/lumen"), "feat"),
            Some(PathBuf::from("/work/lumen-feat"))
        );
        assert_eq!(sibling_destination(Path::new("/"), "feat"), None);
    }

    #[test]
    fn branch_names_follow_git_ref_rules() {
        for good in ["feat", "feature/b", "wt/x-1", "v1.2.3", "a_b"] {
            assert_eq!(validate_branch_name(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "-x",
            "a b",
            "a\tb",
            "a..b",
            "a@{b",
            "a//b",
            "/a",
            "a/",
            ".hidden",
            "a/.hidden",
            "a.",
            "a.lock",
            "a~1",
            "a^",
            "a:b",
            "a?",
            "a*",
            "a[",
            "a\\b",
            "@",
        ] {
            assert!(validate_branch_name(bad).is_err(), "{bad:?} must fail");
        }
        assert!(validate_branch_name(&"a".repeat(201)).is_err());
    }

    #[test]
    fn includes_accept_crlf_lines_and_forward_or_back_slashes() {
        let dir = TestDir::new("includes-crlf");
        let root = dir.join("repo");
        let dest = dir.join("copy");
        assert!(fs::create_dir_all(root.join("cfg")).is_ok());
        assert!(fs::create_dir_all(&dest).is_ok());
        assert!(fs::write(root.join("cfg/a.txt"), "a").is_ok());
        assert!(fs::write(root.join(".env"), "A=1").is_ok());
        assert!(
            fs::write(
                root.join(lumen_core::paths::WORKTREE_INCLUDE_FILE),
                "# comment\r\n.env\r\ncfg\r\n"
            )
            .is_ok()
        );
        copy_includes(&root, &dest);
        assert_eq!(
            fs::read_to_string(dest.join(".env")).ok().as_deref(),
            Some("A=1")
        );
        assert_eq!(
            fs::read_to_string(dest.join("cfg/a.txt")).ok().as_deref(),
            Some("a")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn includes_copy_listed_files_and_skip_escapes_and_symlinks() {
        let dir = TestDir::new("includes");
        let root = dir.join("repo");
        let dest = dir.join("copy");
        assert!(fs::create_dir_all(root.join("cfg/.git")).is_ok());
        assert!(fs::create_dir_all(&dest).is_ok());
        assert!(fs::write(root.join(".env"), "A=1").is_ok());
        assert!(fs::write(root.join("cfg/a.txt"), "a").is_ok());
        assert!(fs::write(root.join("cfg/.git/x"), "x").is_ok());
        assert!(fs::write(dir.join("outside"), "o").is_ok());
        assert!(
            fs::write(
                root.join(lumen_core::paths::WORKTREE_INCLUDE_FILE),
                "# keep\n.env\ncfg\n../outside\n/etc/hosts\n"
            )
            .is_ok()
        );
        copy_includes(&root, &dest);
        assert_eq!(
            fs::read_to_string(dest.join(".env")).ok().as_deref(),
            Some("A=1")
        );
        assert_eq!(
            fs::read_to_string(dest.join("cfg/a.txt")).ok().as_deref(),
            Some("a")
        );
        assert!(!dest.join("cfg/.git").exists());
        assert!(!dest.join("outside").exists());
    }
}

#[cfg(all(test, unix))]
mod include_tests {
    use super::*;
    use crate::test_dir::TestDir;

    #[test]
    fn an_include_that_passes_through_a_symlinked_directory_is_not_copied() {
        let (root, dest, outside) = (
            TestDir::new("inc-root"),
            TestDir::new("inc-dest"),
            TestDir::new("inc-out"),
        );
        assert!(fs::write(outside.join("secret.txt"), "TOPSECRET").is_ok());
        assert!(fs::write(root.join("ok.txt"), "fine").is_ok());
        assert!(std::os::unix::fs::symlink(&*outside, root.join("link")).is_ok());
        assert!(
            fs::write(
                root.join(lumen_core::paths::WORKTREE_INCLUDE_FILE),
                "link/secret.txt\nok.txt\n"
            )
            .is_ok()
        );
        copy_includes(&root, &dest);
        assert!(
            !dest.join("link").join("secret.txt").exists(),
            "a file outside the repository was copied"
        );
        assert_eq!(
            fs::read_to_string(dest.join("ok.txt")).unwrap_or_default(),
            "fine"
        );
    }
}
