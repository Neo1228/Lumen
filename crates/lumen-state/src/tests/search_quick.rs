//! State tests: grep, quick open and token splitting.

use std::fs;
use std::time::Instant;

use super::support::*;
use crate::chat_context::*;
use crate::git::*;
use crate::model::*;
use crate::types::*;
use crate::*;
use lumen_input::KeyInput;
use lumen_integrations::keepawake::KeepAwakeMode;

#[test]
fn workspace_memory_keepawake_notify_and_quick_open_work() {
    let dir = fresh_dir("lumen-state");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("AGENTS.md"), "Always run cargo test.");
    let _ = fs::write(dir.join("src/hello.rs"), "fn main() {}");
    let prompt = compose_system_prompt("base", &dir);
    assert!(prompt.contains("AGENTS.md"));
    assert!(prompt.contains("Always run cargo test."));
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.cwd = dir.to_path_buf();
    state.handle_command("/keepawake always");
    assert_eq!(state.keepawake_mode, KeepAwakeMode::Always);
    state.tick();
    state.handle_command("/keepawake off");
    assert_eq!(state.keepawake_mode, KeepAwakeMode::Off);
    state.handle_command("/notify on");
    assert!(state.notifications);
    state.toggle_notifications();
    assert!(!state.notifications);
    state.toggle_keepawake();
    assert_eq!(state.keepawake_mode, KeepAwakeMode::Busy);
    state.toggle_keepawake();
    assert_eq!(state.keepawake_mode, KeepAwakeMode::Off);
    state.handle_command("/quick hello");
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| msg.text.clone())
        .unwrap_or_default();
    assert!(last.contains("src/hello.rs"), "last={last}");
    assert_eq!(shell_quote("a b"), "'a b'");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn quick_open_and_jump_palettes_work() {
    let dir = fresh_dir("quick-jump");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(workspace.join("src"));
    let _ = fs::write(workspace.join("src/hello.rs"), "fn main() {}\n");
    let _ = fs::write(workspace.join("src/provider.rs"), "pub fn provider() {}\n");
    let _ = fs::write(workspace.join("README.md"), "# fixture\n");
    let _ = fs::write(workspace.join(".env"), "SECRET=1\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_quick_picker_query("hello");
    state.settle_background_jobs(CEILING);
    assert!(
        state
            .quick_results
            .first()
            .is_some_and(|path| path.ends_with("src/hello.rs")),
        "results={:?}",
        state.quick_results
    );
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.picker, PickerKind::None);
    wait_for(&mut state, |s| s.viewer.is_some());
    assert!(
        state
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path.contains("hello.rs")),
        "viewer={:?}",
        state.viewer.as_ref().map(|viewer| viewer.path.clone())
    );
    assert!(
        state
            .recent_files
            .iter()
            .any(|path| path.contains("hello.rs"))
    );
    state.open_quick_picker();
    state.handle_key(KeyInput::Text("provider".into()));
    state.settle_background_jobs(CEILING);
    assert!(
        state
            .quick_results
            .first()
            .is_some_and(|path| path.ends_with("src/provider.rs")),
        "results={:?}",
        state.quick_results
    );
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.picker, PickerKind::None);

    state.new_session();
    state.handle_command("/rename Alpha session");
    let alpha_id = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    state.new_session();
    state.handle_command("/rename Beta session");
    state.open_jump_picker();
    state.handle_key(KeyInput::Text("Alpha".into()));
    assert!(
        state
            .jump_results
            .first()
            .is_some_and(|entry| entry.label.contains("Alpha")),
        "jump={:?}",
        state.jump_results
    );
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        state.active_session().map(|session| session.id.as_str()),
        Some(alpha_id.as_str())
    );
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.open_jump_picker();
    assert!(
        state
            .jump_results
            .iter()
            .any(|entry| matches!(entry.target, JumpTarget::Workspace(_)))
    );
    state.handle_key(KeyInput::Escape);
    // Quick Open must see files created after the first index build.
    let _ = fs::write(workspace.join("src/fresh.rs"), "pub fn fresh() {}\n");
    state.open_quick_picker_query("fresh.rs");
    state.settle_background_jobs(CEILING);
    assert!(
        state
            .quick_results
            .first()
            .is_some_and(|path| path.ends_with("src/fresh.rs")),
        "results={:?}",
        state.quick_results
    );
    state.handle_key(KeyInput::Escape);
    // Opening Quick Open from Settings must leave Settings, and
    // opening the command palette from another tab must return to Chat.
    state.show_settings();
    state.open_quick_picker();
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.handle_key(KeyInput::Escape);
    assert_eq!(
        state.center_tab(),
        CenterTab::Settings,
        "Escape puts back what the picker covered"
    );
    state.show_center(CenterTab::Inbox);
    state.set_picker(PickerKind::Commands);
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert_eq!(state.picker, PickerKind::Commands);
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.center_tab(), CenterTab::Inbox);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn workspace_grep_and_dropped_path_attachment_work() {
    let dir = fresh_dir("grep-drop");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(workspace.join("src"));
    let _ = fs::write(
        workspace.join("src/lib.rs"),
        "fn alpha() {}\nfn needle_here() {}\n",
    );
    let _ = fs::write(workspace.join(".env"), "NEEDLE=secret\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    let results = state.search_workspace("needle", 20);
    assert_eq!(results.len(), 1, "results={results:?}");
    assert!(results[0].starts_with("src/lib.rs:2:"), "{:?}", results[0]);
    state.attach_dropped_path(&workspace.join("src/lib.rs"));
    assert!(state.draft.ends_with("@src/lib.rs "));
    assert_eq!(state.focus(), FocusArea::Chat);
    let _ = fs::remove_dir_all(&dir);
}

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
fn session_search_is_cached_between_frames() {
    let (mut state, dir) = big_state("search-cache", 30, 200, 1500);
    state.search = "zzz-no-match".into();
    let started = Instant::now();
    let first = state.filtered_sessions();
    let cold = started.elapsed();
    let started = Instant::now();
    for _ in 0..20 {
        let again = state.filtered_sessions();
        assert_eq!(again, first);
    }
    let warm = started.elapsed() / 20;
    println!("search cold={cold:?} warm={warm:?}");
    assert!(warm < cold / 2, "cold={cold:?} warm={warm:?}");
    // The cache must notice transcript edits.
    state.sessions[3].messages.clear();
    state.search = "unique-needle".into();
    state.sessions[5]
        .messages
        .push(Msg::user("find unique-needle here"));
    assert_eq!(state.filtered_sessions(), vec![5]);
    state.sessions[5].messages.clear();
    assert!(state.filtered_sessions().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn quick_open_indexes_in_background_and_fills_results_on_tick() {
    let (mut state, dir) = fresh_state("quick-async");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(workspace.join("src"));
    let _ = fs::write(workspace.join("src/needle.rs"), "fn main() {}\n");
    state.set_workspace(&workspace);
    state.open_quick_picker_query("needle");
    assert!(
        state.quick_indexing() || state.quick_results.is_empty() || state.status == "Indexing…"
    );
    assert!(wait_until(|| {
        state.tick();
        !state.quick_indexing()
    }));
    assert!(
        state
            .quick_results
            .iter()
            .any(|path| path.ends_with("needle.rs")),
        "{:?}",
        state.quick_results
    );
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

#[test]
fn grep_runs_in_background_and_posts_results() {
    let (mut state, dir) = fresh_state("grep-async");
    let workspace = dir.join("workspace");
    let _ = fs::write(workspace.join("a.txt"), "first\nneedle here\n");
    state.set_workspace(&workspace);
    state.handle_command("/grep needle");
    assert_eq!(state.status, "Searching…");
    assert!(state.has_pending_io());
    state.settle_background_jobs(CEILING);
    let posted = state
        .active_session()
        .map(|s| {
            s.messages
                .iter()
                .any(|m| m.text.contains("a.txt:2: needle here"))
        })
        .unwrap_or(false);
    assert!(posted, "status: {}", state.status);
}

#[test]
fn slow_quick_index_never_blocks_the_ui_thread() {
    let (mut state, dir) = fresh_state("quick-slow");
    let workspace = dir.join("workspace");
    let _ = fs::write(workspace.join("slowpoke.rs"), "");
    state.set_workspace(&workspace);
    state.index_runner = gated_index;
    // The index worker parks until `workspace/release` exists: still indexing proves the call did not wait.
    state.open_quick_picker_query("slowpoke");
    assert_eq!(state.status, "Indexing…");
    assert!(state.quick_indexing());
    assert!(state.quick_results.is_empty());
    // Typing while indexing keeps the picker usable and does not start a second build.
    state.handle_key(KeyInput::Text("x".into()));
    assert!(state.quick_indexing());
    state.handle_key(KeyInput::Backspace);
    release(&workspace);
    state.settle_background_jobs(CEILING);
    assert!(!state.quick_indexing());
    assert!(
        state
            .quick_results
            .iter()
            .any(|path| path.ends_with("slowpoke.rs")),
        "{:?}",
        state.quick_results
    );
    assert_eq!(state.status, "Ready");
}

#[test]
fn files_created_later_are_found_each_time_the_picker_is_reopened() {
    let (mut state, dir) = fresh_state("quick-stale");
    let workspace = dir.join("workspace");
    let _ = fs::write(workspace.join("seed.rs"), "");
    state.set_workspace(&workspace);
    state.open_quick_picker_query("seed");
    settle(&mut state);
    assert!(
        state
            .quick_results
            .iter()
            .any(|path| path.ends_with("seed.rs"))
    );
    // Files made outside the app: an empty result rebuilds the index, once per picker session.
    for (round, name) in ["first_late.rs", "second_late.rs", "third_late.rs"]
        .into_iter()
        .enumerate()
    {
        let _ = fs::write(workspace.join(name), "");
        state.picker = PickerKind::None;
        state.open_quick_picker_query(&name[..name.len() - 3]);
        settle(&mut state);
        assert!(
            state.quick_results.iter().any(|path| path.ends_with(name)),
            "round {round}: {name} missing from {:?}",
            state.quick_results
        );
    }
}
