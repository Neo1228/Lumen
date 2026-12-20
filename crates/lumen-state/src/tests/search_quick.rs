//! State tests: grep, quick open and token splitting.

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
    let first = state.grep_job.as_ref().map(|job| Arc::clone(&job.cancel));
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
        state.grep_job.is_none()
    }));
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
fn worktreeinclude_copy_is_globally_capped_and_keeps_existing_files() {
    let dir = fresh_dir("wt-include-cap");
    let _ = fs::remove_dir_all(&dir);
    let root = dir.join("root");
    let dest = dir.join("dest");
    for sub in ["a", "b"] {
        let sub_dir = root.join(sub);
        let _ = fs::create_dir_all(&sub_dir);
        for index in 0..320 {
            let _ = fs::write(sub_dir.join(format!("{index:03}.txt")), "x");
        }
        let _ = fs::create_dir_all(dest.join(sub));
    }
    let _ = fs::write(root.join("keep.txt"), "source");
    let _ = fs::write(dest.join("keep.txt"), "existing");
    let _ = fs::write(root.join(".worktreeinclude"), "a\nb\nkeep.txt\n");
    copy_worktree_includes(&root, &dest);
    let copied = ["a", "b"]
        .iter()
        .map(|sub| {
            fs::read_dir(dest.join(sub))
                .map(|it| it.count())
                .unwrap_or(0)
        })
        .sum::<usize>();
    assert!(copied <= 500, "copied {copied} files");
    assert_eq!(copied, 500);
    assert_eq!(
        fs::read_to_string(dest.join("keep.txt")).unwrap_or_default(),
        "existing"
    );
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
            .quick_results
            .iter()
            .any(|path| path.ends_with("elsewhere.rs")),
        "{:?}",
        state.quick_results
    );
}
