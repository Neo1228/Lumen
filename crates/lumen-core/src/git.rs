//! Git environment names and argument lists shared by subprocess and shell callers.

pub use lumen_common::proc::{LOCATION_ENV, clear_location_env};

/// Git flags for literal pathspecs (a file named `*.rs` is a file) and unquoted UTF-8 paths. What
/// a repository could make git run is closed by `lumen_common::proc::git_in`.
pub const SAFE_FLAGS: &[&str] = &["--literal-pathspecs", "-c", "core.quotepath=false"];

/// `git rev-parse --show-toplevel`: the repository root of the working directory.
pub const REV_PARSE_TOPLEVEL: &[&str] = &["rev-parse", "--show-toplevel"];

/// `git rev-parse HEAD`: the current commit object id.
pub const REV_PARSE_HEAD: &[&str] = &["rev-parse", "HEAD"];

/// `git worktree list --porcelain`: worktrees and their metadata, one stanza each.
pub const WORKTREE_LIST_PORCELAIN: &[&str] = &["worktree", "list", "--porcelain"];

/// `git status --porcelain`: short working-tree status, stable machine format.
pub const STATUS_PORCELAIN: &[&str] = &["status", "--porcelain"];

/// `git diff --no-color`: unstaged diff without terminal escape sequences.
pub const DIFF_NO_COLOR: &[&str] = &["diff", "--no-color"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_git_names_are_unique_and_non_empty() {
        let mut names = LOCATION_ENV.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), LOCATION_ENV.len());
        assert!(LOCATION_ENV.iter().all(|name| name.starts_with("GIT_")));
        assert!(SAFE_FLAGS.contains(&"--literal-pathspecs"));
        assert_eq!(REV_PARSE_TOPLEVEL.first(), Some(&"rev-parse"));
        assert_eq!(REV_PARSE_HEAD, &["rev-parse", "HEAD"]);
        assert_eq!(WORKTREE_LIST_PORCELAIN.first(), Some(&"worktree"));
        assert_eq!(STATUS_PORCELAIN, &["status", "--porcelain"]);
        assert_eq!(DIFF_NO_COLOR, &["diff", "--no-color"]);
    }
}
