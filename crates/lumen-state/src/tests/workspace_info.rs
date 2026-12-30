//! Branch and worktree facts read from a workspace folder.

use super::support::*;
use crate::*;
use std::fs;

fn repo(tag: &str, head: &str) -> TestDir {
    let root = fresh_dir(tag);
    let _ = fs::create_dir_all(root.join(".git"));
    let _ = fs::write(root.join(".git/HEAD"), head);
    root
}

#[test]
fn head_parsing_branch_detached_and_outside() {
    let root = repo("wi-head", "ref: refs/heads/feature/x\n");
    assert_eq!(
        workspace_info::read_head(&root).as_deref(),
        Some("feature/x")
    );
    let nested = root.join("a/b");
    let _ = fs::create_dir_all(&nested);
    assert_eq!(
        workspace_info::read_head(&nested).as_deref(),
        Some("feature/x"),
        "walks up"
    );
    let sha = "0123456789abcdef0123456789abcdef01234567";
    let _ = fs::write(root.join(".git/HEAD"), format!("{sha}\n"));
    assert_eq!(workspace_info::read_head(&root).as_deref(), Some("0123456"));
    assert!(is_detached_head("0123456") && !is_detached_head("main"));
    let _ = fs::write(root.join(".git/HEAD"), "garbage");
    assert_eq!(workspace_info::read_head(&root), None);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn linked_worktree_git_file_is_followed() {
    let root = fresh_dir("wi-linked");
    let git_dir = root.join("main/.git/worktrees/w");
    let _ = fs::create_dir_all(&git_dir);
    let _ = fs::write(git_dir.join("HEAD"), "ref: refs/heads/wt\n");
    let work = root.join("w");
    let _ = fs::create_dir_all(&work);
    let _ = fs::write(
        work.join(".git"),
        format!("gitdir: {}\n", git_dir.display()),
    );
    assert_eq!(workspace_info::read_head(&work).as_deref(), Some("wt"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_new_worktree_branch_follows_the_repository_prefix() {
    let (state, dir) = fresh_state("depth-branch");
    assert_eq!(state.default_branch(&dir, "fix"), "wt/fix");
    fs::create_dir_all(dir.join(".lumen")).expect("folder");
    fs::write(dir.join(".lumen/repo.json"), r#"{"branchPrefix":"team/"}"#).expect("config");
    assert_eq!(state.default_branch(&dir, "fix"), "team/fix");
    let _ = fs::remove_dir_all(&dir);
}
