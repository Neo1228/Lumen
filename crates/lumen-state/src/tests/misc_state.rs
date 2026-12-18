//! State tests: inbox, keep-awake, quit and other state flows.

use std::fs;
use std::sync::mpsc;

use super::support::*;
use crate::model::*;
use crate::*;
use lumen_core::dock::{DockEdge, PRIMARY_GROUP};
use lumen_core::tabs::TabKind;
use lumen_input::KeyInput;
use lumen_integrations::keepawake::KeepAwakeMode;

/// Idle ticks must be near-free: no transcript work. Checked by what an idle tick does (it serialises
/// and writes nothing, and asks for no save), not by how long it takes: the latter fails on a busy box.
/// `bench_idle_tick` in `bench.rs` is the timing probe.
#[test]
fn idle_tick_does_no_transcript_work_with_a_large_transcript() {
    let (mut state, dir) = big_state("idle-tick", 30, 200, 1500);
    state.save();
    let stats = &state.store.save_stats;
    let before = (
        stats.requests.get(),
        stats.session_serializations.get(),
        stats.main_writes.get(),
        stats.log_appends.get(),
    );
    for _ in 0..500 {
        state.tick();
    }
    let stats = &state.store.save_stats;
    let after = (
        stats.requests.get(),
        stats.session_serializations.get(),
        stats.main_writes.get(),
        stats.log_appends.get(),
    );
    assert_eq!(before, after, "an idle tick touched the store");
    assert!(!state.save_pending());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn headless_submit_leaves_the_composer_draft_alone() {
    let (mut state, dir) = fresh_state("headless-submit");
    state.draft = "half written thought".into();
    state.cursor = 4;
    state.submit_text("ask something"); // provider is unavailable: the send fails
    assert_eq!(state.draft, "half written thought");
    assert_eq!(state.cursor, 4);
    assert!(!state.draft_dirty);
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| (msg.error, msg.text.clone()));
    assert!(last.as_ref().is_some_and(|(error, _)| *error), "{last:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn inbox_mark_read_toggle_open_and_clear_flow() {
    let (mut state, _dir) = fresh_state("flow-inbox");
    state.handle_command("/new");
    let first = state.sessions[state.active_index()].id.clone();
    state.handle_command("/new");
    let second = state.sessions[state.active_index()].id.clone();
    state.push_inbox("Done A", "first finished", "done", &first);
    state.push_inbox("Done B", "second finished", "done", &second);
    assert_eq!(state.unread_count(), 2);
    state.handle_command("/inbox unread 1");
    assert_eq!(
        state.unread_count(),
        1,
        "toggle must mark the newest entry read"
    );
    state.handle_command("/inbox unread 1");
    assert_eq!(state.unread_count(), 2);
    state.handle_command("/inbox unread 9");
    assert_eq!(state.unread_count(), 2);
    // Opening an entry marks it read and switches to its session.
    let index = state
        .inbox
        .iter()
        .position(|e| e.session_id == first)
        .unwrap_or(0);
    state.select_inbox_entry(index);
    assert!(state.inbox[index].read);
    assert_eq!(state.active_session().map(|s| s.id.clone()), Some(first));
    state.handle_command("/inbox read");
    assert_eq!(state.unread_count(), 0);
    state.handle_command("/inbox clear");
    assert!(state.inbox.is_empty());
}

#[test]
fn quitting_with_jobs_in_flight_drops_them_cleanly() {
    let (mut state, _dir) = editing_state("quit-jobs", "let a = 1;\n");
    state.tools.format_runner = gated_upper;
    state.index_runner = gated_index;
    state.handle_command("/format");
    state.open_quick_picker_query("zzz");
    assert!(state.has_pending_io());
    // Dropping the state is what quitting does; workers finish on their own threads.
    drop(state);
}

#[test]
fn left_column_matches_rail_and_list_widths() {
    // Rail width 40 (divider is the rail's last pixel, x=39);
    // sidebar default 280, clamped 220..500;
    // the content card then starts at x=320 and paints its own 1px left border there.
    let (mut state, dir) = fresh_state("left-column");
    state.handle_resize(1512.0, 948.0);
    state.sidebar_open = true;
    state.sidebar_width = 280.0;
    let widths = state.layout_widths();
    assert_eq!(widths.rail, 40.0);
    assert_eq!(widths.sidebar, 280.0);
    assert_eq!(widths.rail + widths.sidebar, 320.0);
    state.sidebar_width = 100.0;
    assert_eq!(state.layout_widths().sidebar, 220.0);
    state.sidebar_width = 900.0;
    assert_eq!(state.layout_widths().sidebar, 500.0);
    state.sidebar_width = 280.0;
    state.sidebar_open = false;
    assert_eq!(state.layout_widths().sidebar, 0.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reply_to_message_quotes_into_the_draft() {
    let (mut state, dir) = fresh_state("reply");
    if let Some(session) = state.active_session_mut() {
        session.messages.clear();
        session
            .messages
            .push(Msg::user("fix the bug\n```rs\nx\n```"));
        session.messages.push(Msg::assistant("# Done\n- changed x"));
    }
    state.draft = "thanks".into();
    assert!(state.reply_to_message(0));
    assert!(
        state
            .draft
            .starts_with("> Replying to my earlier message:\n> fix the bug\n> x\n\nthanks"),
        "{}",
        state.draft
    );
    assert_eq!(state.cursor, state.draft.len() - "thanks".len());
    state.draft.clear();
    assert!(state.reply_to_message(1));
    assert!(
        state.draft.contains("> Done\n> changed x"),
        "{}",
        state.draft
    );
    assert!(!state.reply_to_message(9));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn keepawake_guard_follows_mode_and_releases_on_off() {
    let (mut state, dir) = fresh_state("keepawake");
    state.set_keepawake_mode(KeepAwakeMode::Off);
    assert!(state.keepawake_guard.is_none());
    state.set_keepawake_mode(KeepAwakeMode::Always);
    assert!(state.keepawake_guard.is_some());
    state.handle_command("/keepawake");
    let text = state
        .active_session()
        .and_then(|s| s.messages.last())
        .map(|m| m.text.clone())
        .unwrap_or_default();
    assert!(text.starts_with("Keep awake: always"), "{text}");
    state.handle_command("/keepawake off");
    assert!(state.keepawake_guard.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sample_data_seed_requires_explicit_truthy_flag() {
    assert!(!sample_data_flag_enabled(None));
    assert!(!sample_data_flag_enabled(Some("")));
    assert!(!sample_data_flag_enabled(Some("0")));
    assert!(!sample_data_flag_enabled(Some("false")));
    assert!(!sample_data_flag_enabled(Some("no")));
    assert!(sample_data_flag_enabled(Some("1")));
    assert!(sample_data_flag_enabled(Some(" true ")));
    assert!(sample_data_flag_enabled(Some("YES")));
    assert!(sample_data_flag_enabled(Some("on")));
    let dir = fresh_dir("clean-first-run");
    let _ = fs::remove_dir_all(&dir);
    let state = State::new_with_data_dir(dir.to_path_buf());
    assert!(!state.sample_data);
    assert_eq!(state.sessions.len(), 1);
    assert_eq!(state.sessions[0].title, "New session");
    assert!(state.sessions[0].messages.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nested_seam_keyboard_status_reports_nested_ratio() {
    let dir = fresh_dir("nested-seam-status");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    let target = state
        .sessions
        .last()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    state.open_tab_in_split_at(TabKind::Session(target), PRIMARY_GROUP, DockEdge::Right);
    let group1 = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP)
        .expect("group1");
    state.open_tab_in_split_at(TabKind::Settings, group1, DockEdge::Bottom);
    let group2 = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP && *group != group1)
        .expect("group2");
    let nested_id = state.dock().parent_split(group2).expect("nested split").0;
    let root_id = state
        .dock()
        .parent_split(PRIMARY_GROUP)
        .expect("root split")
        .0;
    state.bench.set_split_ratio(root_id, 0.5);
    state.bench.set_split_ratio(nested_id, 0.4);
    state.focus_resize_seam(&format!("resize.split.{}", nested_id));
    state.handle_key(KeyInput::Down);
    assert!((state.dock().split_ratio(nested_id).unwrap_or_default() - 0.45).abs() < 0.001);
    assert!(state.status.contains("0.45"), "status={}", state.status);
    assert!(!state.status.contains("0.50"), "status={}", state.status);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn diagnostics_has_run_tracks_empty_completion_and_persists() {
    let dir = fresh_dir("diag-ran");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_external_polling(false);
    assert!(!state.diagnostics_has_run());
    let (tx, rx) = mpsc::channel();
    state.diag.rx = Some(rx);
    state.diag.running = true;
    let _ = tx.send(Vec::new());
    state.tick();
    assert!(state.diagnostics_has_run());
    state.save();
    let reloaded = State::new_with_data_dir(dir.to_path_buf());
    assert!(reloaded.diagnostics_has_run());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn markdown_cache_is_bounded_by_bytes_not_only_by_entries() {
    let (state, _dir) = fresh_state("md-cache-bytes");
    // A streaming reply re-parses a longer text every frame: every version is a new entry.
    let paragraph = "word ".repeat(40);
    let mut text = String::new();
    let mut peak = 0usize;
    for _ in 0..400 {
        text.push_str(&paragraph);
        text.push_str("\n\n");
        let blocks = state.markdown_blocks(&text);
        assert!(!blocks.is_empty());
        peak = peak.max(state.markdown_cache.borrow().cached_bytes());
    }
    assert!(
        peak <= chat::MARKDOWN_CACHE_BYTES + text.len(),
        "cache held {peak} bytes of text"
    );
    // Still a cache: asking again for the same text is a hit.
    let first = state.markdown_blocks(&text);
    let second = state.markdown_blocks(&text);
    assert!(Arc::ptr_eq(&first, &second));
}
