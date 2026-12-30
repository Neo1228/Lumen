//! The main checkout a linked worktree takes its gates from.

use std::path::{Path, PathBuf};

/// The main checkout of the linked worktree at `cwd`, when the repository itself confirms the
/// link (a `.git` file alone could name any folder).
#[must_use]
pub fn main_checkout(cwd: &Path) -> Option<PathBuf> {
    let dot_git = cwd.join(".git");
    if !dot_git.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let git_dir = cwd.join(text.trim().strip_prefix("gitdir: ")?);
    let back = std::fs::read_to_string(git_dir.join("gitdir")).ok()?;
    let real = |path: &Path| lumen_common::paths::canonicalize(path).ok();
    // `git worktree add --relative-paths` writes the link relative to the admin folder.
    if real(&git_dir.join(back.trim()))? != real(&dot_git)? {
        return None;
    }
    let worktrees = git_dir.parent()?;
    let common = worktrees.parent()?;
    if worktrees.file_name()? != "worktrees" || common.file_name()? != ".git" {
        return None;
    }
    real(common.parent()?)
}
