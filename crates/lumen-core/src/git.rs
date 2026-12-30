//! Git environment names and argument lists shared by subprocess and shell callers.

use std::process::Command;

/// Ambient git variables that would point a child at a repository other than the workspace's own.
pub const LOCATION_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_CEILING_DIRECTORIES",
    "GIT_DISCOVERY_ACROSS_FILESYSTEM",
    "GIT_PREFIX",
    "GIT_QUARANTINE_PATH",
];

/// Shell environment prefix for read-only git commands: no optional index lock (a read must not
/// block the user's own commands) and no credential prompt (a prompt would hang a worker).
pub const READ_ENV: &str = "GIT_OPTIONAL_LOCKS=0 GIT_TERMINAL_PROMPT=0";

/// Git flags for literal pathspecs (a file named `*.rs` is a file), unquoted UTF-8 paths, and no
/// file-system monitor, which a repository's configuration can point at any program.
pub const SAFE_FLAGS: &str =
    "--literal-pathspecs -c core.quotepath=false -c core.fsmonitor=false";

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

/// Remove the ambient git location variables from `command` so it reads the repository in its
/// own working directory.
pub fn clear_location_env(command: &mut Command) {
    for name in LOCATION_ENV {
        command.env_remove(name);
    }
}

/// Shell fragment that unsets [`LOCATION_ENV`] (`unset A B ...`) for POSIX shells.
pub fn location_env_unset() -> String {
    format!("unset {}", LOCATION_ENV.join(" "))
}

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
        assert!(READ_ENV.contains("GIT_TERMINAL_PROMPT=0"));
        assert!(READ_ENV.contains("GIT_OPTIONAL_LOCKS=0"));
        assert!(SAFE_FLAGS.contains("--literal-pathspecs"));
        assert_eq!(REV_PARSE_TOPLEVEL.first(), Some(&"rev-parse"));
        assert_eq!(REV_PARSE_HEAD, &["rev-parse", "HEAD"]);
        assert_eq!(WORKTREE_LIST_PORCELAIN.first(), Some(&"worktree"));
        assert_eq!(STATUS_PORCELAIN, &["status", "--porcelain"]);
        assert_eq!(DIFF_NO_COLOR, &["diff", "--no-color"]);
        assert!(location_env_unset().starts_with("unset GIT_DIR "));
    }
}
