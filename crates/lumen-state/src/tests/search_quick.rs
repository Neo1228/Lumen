//! State tests: grep, quick open and token splitting.

// The tests using these run on Unix only.
#![cfg_attr(
    not(unix),
    allow(unused_imports, dead_code, reason = "not used on this platform")
)]

use std::fs;

use super::support::*;
use crate::git::*;
use crate::*;

#[test]
fn a_new_grep_cancels_the_previous_scan_and_an_identical_one_coalesces() {
    let dir = fresh_dir("grep-cancel");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("a.txt"), "needle\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.start_grep("needle", 10);
    let first = state
        .files
        .grep_job
        .as_ref()
        .map(|job| Arc::clone(&job.cancel));
    let Some(first) = first else {
        panic!("grep job did not start");
    };
    state.start_grep("needle", 10);
    assert!(
        !first.load(std::sync::atomic::Ordering::Relaxed),
        "an identical in-flight search is reused, not cancelled"
    );
    state.start_grep("other", 10);
    assert!(
        first.load(std::sync::atomic::Ordering::Relaxed),
        "a superseding search cancels the previous scan"
    );
    assert!(wait_until(|| {
        state.tick();
        state.files.grep_job.is_none()
    }));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn grep_takes_a_regular_expression_or_literal_text() {
    let dir = fresh_dir("grep-regex");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("a.txt"), "Call(x)\ncall y\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    let mut grep = |query: &str| {
        state.status = StatusMessage::info("");
        state.start_grep(query, 10);
        assert!(wait_until(|| {
            state.tick();
            state.files.grep_job.is_none()
        }));
        state.active_session().map_or_else(String::new, |session| {
            session
                .messages
                .last()
                .map_or_else(String::new, |message| message.text.clone())
        })
    };
    let found = grep(r"^call\b.y$");
    assert!(
        found.contains("a.txt:2") && !found.contains("a.txt:1"),
        "{found}"
    );
    let found = grep("-F call(");
    assert!(
        found.contains("a.txt:1") && !found.contains("a.txt:2"),
        "{found}"
    );
    state.start_grep("call(", 10);
    assert!(
        state.files.grep_job.is_none(),
        "an invalid pattern starts nothing"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn worktreeinclude_skips_symlinks() {
    let dir = fresh_dir("wt-include-symlink");
    let _ = fs::remove_dir_all(&dir);
    let root = dir.join("root");
    let dest = dir.join("dest");
    let outside = dir.join("outside.txt");
    let _ = fs::create_dir_all(&root);
    let _ = fs::create_dir_all(&dest);
    let _ = fs::write(&outside, "secret\n");
    let _ = std::os::unix::fs::symlink(&outside, root.join("leak.txt"));
    let _ = fs::write(root.join(".worktreeinclude"), "leak.txt\n");
    copy_worktree_includes(&root, &dest);
    assert!(!dest.join("leak.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn quick_index_result_for_previous_workspace_is_ignored() {
    let (mut state, dir) = fresh_state("quick-switch");
    let other = dir.join("other");
    let _ = fs::create_dir_all(&other);
    let _ = fs::write(other.join("elsewhere.rs"), "");
    state.open_quick_picker_query("elsewhere");
    state.set_workspace(&other);
    state.open_quick_picker_query("elsewhere");
    state.settle_background_jobs(CEILING);
    assert!(
        state
            .palette
            .quick_results
            .iter()
            .any(|path| path.ends_with("elsewhere.rs")),
        "{:?}",
        state.palette.quick_results
    );
}
