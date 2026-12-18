//! File operations, plugin changes and saves that used to touch the disk on the UI thread: the
//! command returns with the work still pending (`Working…` in the status line), and the outcome
//! lands on tick.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::support::*;
use crate::model::{Msg, Session};
use crate::status::StatusKind;
use crate::*;

fn assert_pending(state: &State, what: &str) {
    assert!(state.has_pending_io(), "{what}: ran inline");
    assert_eq!(
        state.status.kind(),
        StatusKind::Working,
        "{what}: {}",
        state.status
    );
}

#[test]
fn create_move_and_delete_return_before_the_disk_is_touched() {
    let (mut state, _dir) = fresh_state("ops-pending");
    state.handle_command("/newfile notes/a.txt");
    assert_pending(&state, "/newfile");
    settle(&mut state);
    assert!(state.cwd.join("notes/a.txt").is_file());
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "notes/a.txt")
    });

    state.handle_command("/newdir pkg");
    assert_pending(&state, "/newdir");
    settle(&mut state);
    assert!(state.cwd.join("pkg").is_dir());

    state.handle_command("/mv notes/a.txt notes/b.txt");
    assert_pending(&state, "/mv");
    settle(&mut state);
    assert!(state.cwd.join("notes/b.txt").is_file());
    assert!(state.viewer.is_none(), "the moved file's viewer closes");

    state.handle_command("/rm notes/b.txt");
    assert_pending(&state, "/rm");
    settle(&mut state);
    assert!(state.status.contains("Trash"), "{}", state.status);
    state.handle_command("/undelete");
    assert_pending(&state, "/undelete");
    settle(&mut state);
    assert!(state.cwd.join("notes/b.txt").is_file());

    state.duplicate_path("notes/b.txt");
    assert_pending(&state, "duplicate");
    settle(&mut state);
    assert!(state.cwd.join("notes/b copy.txt").is_file());
}

#[test]
fn a_failed_operation_says_so_and_changes_nothing() {
    let (mut state, _dir) = fresh_state("ops-fail");
    fs::write(state.cwd.join("taken"), "x").unwrap();
    state.handle_command("/newfile taken");
    settle(&mut state);
    assert_eq!(state.status, "taken already exists");
    assert_eq!(fs::read_to_string(state.cwd.join("taken")).unwrap(), "x");
    state.handle_command("/mv missing elsewhere");
    settle(&mut state);
    assert_eq!(state.status, "missing does not exist");
    state.handle_command("/rm nothing-here");
    settle(&mut state);
    assert_eq!(state.status, "nothing-here does not exist");
    assert!(!state.cwd.join("elsewhere").exists());
}

#[test]
fn a_result_for_a_workspace_left_behind_does_not_touch_the_new_one() {
    let (mut state, dir) = fresh_state("ops-moved");
    let other = dir.join("other");
    fs::create_dir_all(&other).unwrap();
    settle(&mut state);
    let first = state.cwd.clone();
    state.handle_command("/newfile late.txt");
    state.set_workspace(&other);
    settle(&mut state);
    assert!(
        first.join("late.txt").is_file(),
        "the file was made where it was asked"
    );
    assert!(!other.join("late.txt").exists());
    assert!(
        state.viewer.is_none(),
        "the new workspace's viewer is untouched"
    );
    assert!(
        state.status.contains("previous workspace"),
        "honest about where it landed: {}",
        state.status
    );
}

fn write_plugin(root: &Path, id: &str) {
    let plugin = root.join(".lumen/plugins").join(id);
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("lumen-plugin.json"),
        format!(r#"{{"name":"{id}","version":"1"}}"#),
    )
    .unwrap();
}

#[test]
fn plugin_changes_write_and_rediscover_on_a_worker() {
    let (mut state, _dir) = fresh_state("plug-pending");
    write_plugin(&state.cwd.clone(), "scout");
    state.handle_command("/plugins reload");
    assert_pending(&state, "/plugins reload");
    settle(&mut state);
    assert_eq!(state.status, "1 plugin discovered");

    state.handle_command("/plugins trust scout");
    assert_pending(&state, "/plugins trust");
    assert!(
        state.plugins.iter().all(|p| !p.trusted),
        "the list changes when the write has landed, not before"
    );
    settle(&mut state);
    assert!(state.plugins.iter().all(|p| p.trusted), "{}", state.status);
    assert_eq!(state.status, "Plugin state updated: trust scout");

    state.toggle_plugin_enabled("scout");
    assert_pending(&state, "toggle enabled");
    settle(&mut state);
    assert!(
        state.status.starts_with("Plugin scout "),
        "{}",
        state.status
    );
}

#[test]
fn two_quick_plugin_toggles_both_reach_the_state_file() {
    // Each write reads plugin-state.json, changes one field and writes it back: run unserialized,
    // one of two toggles fired back to back could be lost.
    for round in 0..8 {
        let (mut state, _dir) = fresh_state(&format!("plug-race-{round}"));
        if round % 2 == 0 {
            write_plugin(&state.cwd.clone(), "scout");
            write_plugin(&state.cwd.clone(), "tracker");
        } else {
            write_plugin(&state.cwd.clone(), "tracker");
            write_plugin(&state.cwd.clone(), "scout");
        }
        state.handle_command("/plugins reload");
        settle(&mut state);
        state.toggle_plugin_trusted("scout");
        state.toggle_plugin_trusted("tracker");
        state.toggle_plugin_enabled("scout");
        settle(&mut state);
        let scout = state.plugins.iter().find(|p| p.id == "scout");
        let tracker = state.plugins.iter().find(|p| p.id == "tracker");
        assert!(
            scout.is_some_and(|p| p.trusted),
            "round {round}: scout trusted"
        );
        assert!(
            tracker.is_some_and(|p| p.trusted),
            "round {round}: tracker trusted"
        );
        assert!(
            scout.is_some_and(|p| p.enabled != tracker.is_some_and(|t| t.enabled)),
            "round {round}: only scout toggled"
        );
    }
}

#[test]
fn an_unknown_plugin_is_refused_without_a_worker() {
    let (mut state, _dir) = fresh_state("plug-ghost");
    wait_for(&mut state, |s| !s.has_pending_io());
    state.handle_command("/plugins trust ghost");
    assert!(!state.has_pending_io());
    assert!(
        state.status.starts_with("Plugin error: no plugin 'ghost'"),
        "{}",
        state.status
    );
    state.handle_command("/plugins frobnicate");
    assert!(!state.has_pending_io());
    assert!(
        state.status.contains("Unknown /plugin subcommand"),
        "{}",
        state.status
    );
}

// ---- the store streamed instead of built as one string ----

fn desktop(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    state.store.save_debounce = Duration::from_millis(1);
    (state, dir)
}

fn cold_session_state(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = desktop(tag);
    state.sessions.push(Session {
        id: "long-1".into(),
        parent_id: None,
        title: "Long".into(),
        badge: "L".into(),
        badge_color: 1,
        messages: (0..80)
            .map(|n| Msg::user(format!("message {n} \"q\"\nx")))
            .collect(),
        updated: 1_000,
        unread: false,
    });
    state.save();
    settle_save(&mut state);
    assert_eq!(
        state.evict_cold_transcripts(50, 60),
        1,
        "the long session went cold"
    );
    (state, dir)
}

fn settle_save(state: &mut State) {
    assert!(wait_until(|| {
        state.tick();
        *state.save_status() == SaveStatus::Idle && !state.save_pending()
    }));
}

fn message_count(state: &State, id: &str) -> usize {
    state
        .sessions
        .iter()
        .find(|s| s.id == id)
        .map_or(0, |s| s.messages.len())
}

#[test]
fn the_writer_thread_streams_a_cold_session_from_its_spill_file() {
    let (mut state, dir) = cold_session_state("stream-cold");
    state.sessions[0].title = "renamed".into();
    state.save();
    settle_save(&mut state);
    assert!(state.is_cold("long-1"), "saving does not wake it");
    let reloaded = reload(&dir);
    assert_eq!(message_count(&reloaded, "long-1"), 80);
    assert_eq!(reloaded.sessions[0].title, "renamed");
}

#[test]
fn a_store_written_by_streaming_equals_the_one_whole_value_encoding() {
    let (mut state, dir) = cold_session_state("stream-equal");
    state.save();
    settle_save(&mut state);
    let streamed = fs::read_to_string(dir.join("data/sessions.json")).unwrap();
    // The same state encoded as one value, the way the store was written before it streamed.
    state.hydrate_all_cold();
    let blobs = state
        .sessions
        .iter()
        .map(|s| serde_json::to_string(s).unwrap())
        .collect::<Vec<_>>()
        .join(",");
    let array = serde_json::value::RawValue::from_string(format!("[{blobs}]")).unwrap();
    let whole = serde_json::to_string_pretty(&state.store_view(&*array)).unwrap();
    assert_eq!(streamed, whole);
}

#[test]
fn the_log_checkpoint_streamed_with_a_cold_session_recovers_the_whole_session() {
    let (state, dir) = cold_session_state("stream-log");
    drop(state);
    // Lose the store: the recovery log alone must bring the long session back.
    let store = dir.join("data/sessions.json");
    fs::write(&store, "{ not json").unwrap();
    let recovered = reload(&dir);
    assert_eq!(message_count(&recovered, "long-1"), 80);
}

#[test]
fn a_spill_file_that_changed_length_stops_the_save_and_leaves_the_store_alone() {
    let (mut state, dir) = cold_session_state("stream-torn");
    let spill = state
        .store
        .sessions_cache
        .borrow()
        .spill_of("long-1")
        .map(|spill| spill.path.clone())
        .unwrap();
    // Not a missing file (that one is rebuilt from the store): a file that is there but cut short.
    let mut text = fs::read(&spill).unwrap();
    text.truncate(text.len() / 2);
    fs::write(&spill, text).unwrap();
    state.sessions[0].title = "must not be saved without the transcript".into();
    state.save();
    settle_save(&mut state);
    assert_eq!(
        message_count(&state, "long-1"),
        80,
        "a cut-short spill is rebuilt from the store, never saved as it is"
    );
    let reloaded = reload(&dir);
    assert_eq!(
        message_count(&reloaded, "long-1"),
        80,
        "the transcript survived"
    );
}

/// What `set_workspace` still does on the UI thread: `is_dir` and `canonicalize`. Printed, never
/// asserted (a network mount is slower than a local disk by orders of magnitude).
#[test]
#[ignore = "timing probe; prints the cost"]
fn probe_workspace_validation_cost() {
    use std::time::Instant;
    let (state, _dir) = fresh_state("ws-cost");
    let deep = state.cwd.join("a/b/c/d/e");
    fs::create_dir_all(&deep).unwrap();
    for (label, path) in [("workspace", state.cwd.clone()), ("5 levels deep", deep)] {
        let runs = 2000;
        let start = Instant::now();
        for _ in 0..runs {
            let _ = std::hint::black_box(path.is_dir());
            let _ = std::hint::black_box(fs::canonicalize(&path));
        }
        eprintln!(
            "is_dir + canonicalize, {label}: {:?} per call",
            start.elapsed() / runs
        );
    }
}
