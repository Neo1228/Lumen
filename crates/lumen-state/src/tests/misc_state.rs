//! State tests: inbox, keep-awake, quit and other state flows.

use std::fs;

use super::support::*;
use crate::*;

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
fn quitting_with_jobs_in_flight_drops_them_cleanly() {
    let (mut state, _dir) = editing_state("quit-jobs", "let a = 1;\n");
    state.code.tools.format_runner = gated_upper;
    state.palette.index_runner = gated_index;
    state.handle_command("/format");
    state.open_quick_picker_query("zzz");
    assert!(state.has_pending_io());
    // Dropping the state is what quitting does; workers finish on their own threads.
    drop(state);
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
    assert!(!state.host.sample_data);
    assert_eq!(state.chats.sessions.len(), 1);
    assert_eq!(state.chats.sessions[0].title, "New session");
    assert!(state.chats.sessions[0].messages.is_empty());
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
        peak = peak.max(state.transcript.markdown_cache.borrow().cached_bytes());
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
