//! Cold transcripts (a long idle session leaves memory, the store keeps it) and the workspace
//! extensions read that runs off the UI thread.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::support::*;
use crate::model::{Msg, Session};
use crate::persist::{DRAFT_FILE, read_persisted};
use crate::types::JumpTarget;
use crate::*;
use lumen_core::timeutil::now_secs;

/// A message of roughly `size` bytes, different for every `n`.
fn message(n: usize, size: usize) -> Msg {
    let mut text = format!("message {n}: ");
    while text.len() < size {
        text.push_str("lorem ipsum dolor sit amet, consectetur adipiscing elit ");
    }
    text.truncate(size);
    if n.is_multiple_of(2) {
        Msg::user(text)
    } else {
        Msg::assistant(text)
    }
}

/// A long session that is not the active one and was last touched long ago.
fn add_long_session(state: &mut State, messages: usize, size: usize) -> String {
    let session = Session {
        id: "long-1".into(),
        parent_id: None,
        title: "Long session".into(),
        badge: "L".into(),
        badge_color: 1,
        messages: (0..messages).map(|n| message(n, size)).collect(),
        updated: 1_000,
        unread: false,
    };
    state.sessions.push(session);
    state.save();
    "long-1".into()
}

fn long_index(state: &State, id: &str) -> usize {
    state
        .sessions
        .iter()
        .position(|session| session.id == id)
        .unwrap_or(usize::MAX)
}

fn stored_messages(dir: &Path, id: &str) -> usize {
    read_persisted(&dir.join("data/sessions.json"))
        .and_then(|store| store.sessions.into_iter().find(|s| s.id == id))
        .map_or(0, |session| session.messages.len())
}

fn texts(state: &State, id: &str) -> Vec<String> {
    state
        .sessions
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.messages.iter().map(|m| m.text.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn a_cold_session_leaves_memory_but_never_the_store() {
    let (mut state, dir) = fresh_state("cold-store");
    let id = add_long_session(&mut state, 60, 300);
    let before = texts(&state, &id);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    let index = long_index(&state, &id);
    assert!(state.sessions[index].messages.is_empty(), "stub is empty");
    assert!(state.is_cold(&id));
    assert_eq!(state.cold_message_count(&id), Some(60));
    assert!(
        state
            .cold_preview(&id)
            .is_some_and(|text| text.starts_with("message 59")),
        "preview"
    );
    // Saves keep writing the whole transcript.
    state.sessions[0].title = "Renamed active".into();
    state.save();
    assert_eq!(stored_messages(&dir, &id), 60);
    assert!(state.is_cold(&id), "a save does not wake a cold session");
    // Restart: the store loads it whole.
    let reloaded = State::new_with_data_dir(dir.join("data"));
    assert_eq!(texts(&reloaded, &id), before);
    // Selecting loads it back in memory, equal to what left.
    state.select_session(index);
    assert!(!state.is_cold(&id));
    assert_eq!(texts(&state, &id), before);
    state.save();
    assert_eq!(stored_messages(&dir, &id), 60);
}

#[test]
fn the_active_a_busy_and_a_short_session_stay_in_memory() {
    let (mut state, _dir) = fresh_state("cold-guards");
    let id = add_long_session(&mut state, 60, 100);
    let index = long_index(&state, &id);
    state.active = index;
    assert_eq!(state.evict_cold_transcripts(50, 60), 0, "active session");
    state.active = 0;
    assert_eq!(state.evict_cold_transcripts(100, 60), 0, "too short");
    state.sessions[index].updated = now_secs();
    assert_eq!(state.evict_cold_transcripts(50, 60), 0, "not idle yet");
    state.sessions[index].updated = 1_000;
    state.spawn_task(
        "busy",
        || std::thread::sleep(Duration::from_millis(150)),
        |_, ()| {},
    );
    assert_eq!(state.evict_cold_transcripts(50, 60), 0, "a task is running");
    settle(&mut state);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1, "quiet again");
}

#[test]
fn a_touched_cold_session_loads_back_before_it_is_saved() {
    let (mut state, dir) = fresh_state("cold-touch");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    let index = long_index(&state, &id);
    // A background result lands on the stub: the new message follows the loaded ones.
    state.sessions[index]
        .messages
        .push(Msg::system("late note"));
    state.save();
    assert!(!state.is_cold(&id));
    let all = texts(&state, &id);
    assert_eq!(all.len(), 61);
    assert_eq!(all.last().map(String::as_str), Some("late note"));
    assert!(all[0].starts_with("message 0"));
    assert_eq!(stored_messages(&dir, &id), 61);
    // A rename (metadata only) also loads it back instead of saving a stub.
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    state.sessions[index].title = "Renamed".into();
    state.save();
    assert_eq!(stored_messages(&dir, &id), 61);
}

#[test]
fn a_missing_spill_file_is_rebuilt_from_the_store() {
    let (mut state, dir) = fresh_state("cold-missing");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    let _ = fs::remove_dir_all(dir.join("data/transcripts"));
    state.save();
    assert!(!state.is_cold(&id), "hydrated from the store");
    assert_eq!(texts(&state, &id).len(), 60);
    assert_eq!(stored_messages(&dir, &id), 60);
}

#[test]
fn another_window_writing_the_store_never_loses_a_cold_transcript() {
    let (mut state, dir) = fresh_state("cold-external");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    {
        let mut other = State::new_with_data_dir(dir.join("data"));
        other.new_session();
        other.sessions[0].title = "From another window".into();
        other.save();
    }
    state.sessions[0].title = "Mine".into();
    state.save();
    assert_eq!(stored_messages(&dir, &id), 60, "transcript intact");
    assert!(
        state
            .sessions
            .iter()
            .any(|s| s.title == "From another window"),
        "the other window's session merged"
    );
    assert!(state.is_cold(&id), "a foreign change left it cold");
    assert_eq!(state.cold_message_count(&id), Some(60));
    state.select_session(long_index(&state, &id));
    assert_eq!(texts(&state, &id).len(), 60);
}

#[test]
fn an_external_edit_to_a_cold_transcript_loads_the_newer_copy() {
    let (mut state, dir) = fresh_state("cold-external-edit");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    {
        let mut other = State::new_with_data_dir(dir.join("data"));
        let index = long_index(&other, &id);
        other.sessions[index]
            .messages
            .push(Msg::user("written elsewhere"));
        other.save();
    }
    state.save();
    assert!(!state.is_cold(&id), "a changed disk copy is merged");
    let all = texts(&state, &id);
    assert_eq!(all.len(), 61);
    assert_eq!(all.last().map(String::as_str), Some("written elsewhere"));
    assert_eq!(stored_messages(&dir, &id), 61);
}

#[test]
fn an_external_delete_of_a_cold_transcript_removes_it_without_loading() {
    let (mut state, dir) = fresh_state("cold-external-delete");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    {
        let mut other = State::new_with_data_dir(dir.join("data"));
        let index = long_index(&other, &id);
        other.sessions.remove(index);
        other.save();
    }
    state.save();
    assert!(!state.is_cold(&id));
    assert_eq!(long_index(&state, &id), usize::MAX);
    assert_eq!(stored_messages(&dir, &id), 0);
}

#[test]
fn deleting_a_cold_session_removes_its_spill_file() {
    let (mut state, dir) = fresh_state("cold-delete");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    let spills = |dir: &Path| -> usize {
        fs::read_dir(dir.join("data/transcripts"))
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|pid| fs::read_dir(pid.path()).into_iter().flatten().flatten())
            .count()
    };
    assert_eq!(spills(&dir), 1);
    let index = long_index(&state, &id);
    state.sessions.remove(index);
    state.save();
    assert_eq!(spills(&dir), 0);
    assert_eq!(stored_messages(&dir, &id), 0);
}

#[test]
fn quick_open_shows_the_last_message_of_a_cold_session() {
    let (mut state, _dir) = fresh_state("cold-jump");
    let id = add_long_session(&mut state, 60, 100);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    state.open_jump_picker();
    let detail = state
        .jump_results
        .iter()
        .find(|entry| matches!(&entry.target, JumpTarget::Session(s) if s == &id))
        .map(|entry| entry.detail.clone());
    assert!(
        detail.is_some_and(|text| text.starts_with("message 59")),
        "preview of a cold session"
    );
}

/// 50,000 messages of 400 bytes: what stays in memory before and after the session goes cold.
#[test]
fn fifty_thousand_messages_leave_memory_when_the_session_goes_cold() {
    let (mut state, dir) = fresh_state("cold-50k");
    let id = add_long_session(&mut state, 50_000, 400);
    let resident_before = state.resident_transcript_bytes();
    let json_bytes = fs::metadata(dir.join("data/sessions.json")).map_or(0, |m| m.len());
    assert_eq!(state.evict_cold_transcripts(2_000, 60), 1);
    let resident_after = state.resident_transcript_bytes();
    eprintln!(
        "50k x 400 B: store {json_bytes} B, resident before {resident_before} B, after {resident_after} B"
    );
    assert!(
        resident_before > 20_000_000,
        "the session was resident: {resident_before}"
    );
    assert!(
        resident_after < 1_000_000,
        "a cold transcript keeps almost nothing: {resident_after}"
    );
    state.sessions[0].title = "touch".into();
    state.save();
    assert_eq!(stored_messages(&dir, &id), 50_000);
    assert!(
        state.resident_transcript_bytes() < 1_000_000,
        "saving does not bring it back"
    );
    // A write by another window (same transcript on disk) does not wake it either.
    {
        let mut other = State::new_with_data_dir(dir.join("data"));
        other.new_session();
        other.save();
    }
    state.save();
    assert_eq!(stored_messages(&dir, &id), 50_000);
    assert!(state.is_cold(&id), "a foreign write leaves it cold");
    assert!(
        state.resident_transcript_bytes() < 1_000_000,
        "merging a foreign write does not bring it back: {}",
        state.resident_transcript_bytes()
    );
    state.select_session(long_index(&state, &id));
    assert_eq!(texts(&state, &id).len(), 50_000);
}

/// Process memory around the same cycle (`ps`); printed, never asserted, because the allocator
/// decides when freed pages return to the system.
#[test]
#[ignore = "prints process RSS; run by hand"]
fn rss_probe_for_fifty_thousand_messages() {
    fn rss_kib() -> u64 {
        std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .parse()
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    }
    let (mut state, _dir) = fresh_state("cold-rss");
    let base = rss_kib();
    let id = add_long_session(&mut state, 50_000, 400);
    let loaded = rss_kib();
    state.evict_cold_transcripts(2_000, 60);
    let evicted = rss_kib();
    state.select_session(long_index(&state, &id));
    let back = rss_kib();
    eprintln!(
        "RSS KiB: base {base}, session loaded and saved {loaded}, cold {evicted}, selected again {back}"
    );
}

/// Timing of the 50,000-message save cycle (sync, desktop submit, cold eviction and reload).
#[test]
#[ignore = "timing probe; run by hand"]
fn bench_fifty_thousand_save_and_cold_cycle() {
    use std::time::Instant;
    let (mut state, dir) = fresh_state("save-50k-bench");
    let id = add_long_session(&mut state, 50_000, 400);
    let index = long_index(&state, &id);
    let t = Instant::now();
    state.save();
    let unchanged = t.elapsed();

    let (ser0, main0, log0) = (
        state.store.save_stats.session_serializations.get(),
        state.store.save_stats.main_bytes.get(),
        state.store.save_stats.log_bytes.get(),
    );
    state.sessions[index].messages.push(message(50_000, 400));
    let t = Instant::now();
    state.save();
    let one_message = t.elapsed();
    let (ser, main, log) = (
        state.store.save_stats.session_serializations.get() - ser0,
        state.store.save_stats.main_bytes.get() - main0,
        state.store.save_stats.log_bytes.get() - log0,
    );

    state.store.save_debounce = Duration::from_millis(1);
    state.sessions[index].messages.push(message(50_001, 400));
    let t = Instant::now();
    state.save_now();
    let async_submit = t.elapsed();
    let t = Instant::now();
    state.flush_saves();
    let async_total = t.elapsed();
    state.store.save_debounce = Duration::ZERO;

    let t = Instant::now();
    assert_eq!(state.evict_cold_transcripts(2_000, 60), 1);
    let evict = t.elapsed();
    assert!(state.is_cold(&id));
    let t = Instant::now();
    assert!(state.hydrate_session(&id));
    let hydrate = t.elapsed();
    // What the removed `RawValue::from_string` pass and the fsync cost on the same 24 MiB text.
    let text = {
        let session = &state.sessions[index];
        let mut buf = Vec::new();
        let _ = serde_json::to_writer(&mut buf, session);
        String::from_utf8(buf).unwrap_or_default()
    };
    let t = Instant::now();
    let _ = serde_json::value::RawValue::from_string(text.clone());
    let rawvalue_scan = t.elapsed();
    let target = dir.join("probe-write");
    let t = Instant::now();
    let _ = lumen_core::fsutil::write_private(&target, text.as_bytes());
    let fsync_write = t.elapsed();
    let t = Instant::now();
    let _ = fs::write(&target, text.as_bytes());
    let plain_write = t.elapsed();
    eprintln!(
        "50k: unchanged_save={unchanged:?} one_message_sync={one_message:?} (serialized={ser}, main={}KB, log={}KB) async_submit={async_submit:?} async_total={async_total:?} evict={evict:?} hydrate={hydrate:?} rawvalue_scan={rawvalue_scan:?} fsync_write={fsync_write:?} plain_write={plain_write:?}",
        main / 1024,
        log / 1024
    );
    let _ = fs::remove_dir_all(&dir);
}

// ---- the workspace extensions read ----

fn write_plugin(root: &Path, id: &str) {
    let plugin = root.join(".lumen/plugins").join(id);
    fs::create_dir_all(&plugin).expect("plugin dir");
    fs::write(
        plugin.join("lumen-plugin.json"),
        format!(r#"{{"name":"{id}","version":"1"}}"#),
    )
    .expect("manifest");
}

#[test]
fn switching_workspace_reads_plugins_off_the_ui_thread() {
    let (mut state, dir) = fresh_state("ext-async");
    let other = dir.join("other");
    write_plugin(&other, "scout");
    settle(&mut state);
    state.set_workspace(&other);
    assert!(
        state.plugins.is_empty(),
        "no plugin of the old workspace stays live"
    );
    assert!(state.has_pending_io(), "the read is still running");
    settle(&mut state);
    assert!(
        state.plugins.iter().any(|plugin| plugin.id == "scout"),
        "the plugin of the new workspace arrives on tick"
    );
}

#[test]
fn a_read_for_a_workspace_left_behind_is_dropped() {
    let (mut state, dir) = fresh_state("ext-stale");
    let (first, second) = (dir.join("first"), dir.join("second"));
    write_plugin(&first, "one");
    write_plugin(&second, "two");
    settle(&mut state);
    state.set_workspace(&first);
    state.set_workspace(&second);
    settle(&mut state);
    let ids: Vec<&str> = state.plugins.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["two"]);
}

// ---- the draft autosave ----

#[test]
fn the_idle_draft_autosave_writes_on_a_worker() {
    let (mut state, dir) = fresh_state("draft-bg");
    state.draft = "half a thought".into();
    state.cursor = 4;
    state.draft_dirty = true;
    state.last_autosave = Instant::now() - Duration::from_secs(2);
    state.tick();
    assert!(
        state.store.draft_write.borrow().is_some(),
        "the write was handed to a worker, not done inline"
    );
    assert!(state.has_pending_io());
    let file = dir.join("data").join(DRAFT_FILE);
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io() && file.is_file()
    }));
    assert!(
        fs::read_to_string(&file).is_ok_and(|text| text.contains("half a thought")),
        "draft on disk"
    );
}

#[test]
fn a_draft_typed_just_before_exit_is_kept() {
    let (mut state, dir) = fresh_state("draft-exit");
    state.draft = "typed and quit".into();
    state.draft_dirty = true;
    drop(state);
    let reopened = State::new_with_data_dir(dir.join("data"));
    assert_eq!(reopened.draft, "typed and quit");
}
