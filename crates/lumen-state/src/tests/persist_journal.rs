//! Incremental session journal: migration from a legacy `sessions.json`, small deltas on a
//! large store, torn-tail recovery, snapshot/journal mismatch and periodic compaction.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::support::*;
use crate::persist::read_persisted;
use crate::*;

const LEGACY_V4: &str = include_str!("golden/store_v4.json");

fn big_session(id: &str, messages: usize, bytes: usize) -> Session {
    let mut session = Session {
        id: id.into(),
        parent_id: None,
        title: "Big session".into(),
        badge: "B".into(),
        badge_color: 1,
        messages: Vec::new(),
        updated: 1000,
        unread: false,
    };
    let mut text = String::new();
    while text.len() < bytes {
        text.push_str("lorem ipsum dolor sit amet, consectetur adipiscing elit ");
    }
    text.truncate(bytes);
    session.messages = (0..messages)
        .map(|n| {
            let mut msg = if n % 2 == 0 {
                Msg::user(format!("{n}: {text}"))
            } else {
                Msg::assistant(format!("{n}: {text}"))
            };
            msg.tokens = n as u64;
            msg
        })
        .collect();
    session
}

fn journal_path(dir: &Path) -> PathBuf {
    dir.join("data").join(lumen_core::paths::SESSIONS_LOG_FILE)
}

fn stored_len(dir: &Path) -> u64 {
    fs::metadata(dir.join("data/sessions.json")).map_or(0, |meta| meta.len())
}

fn stored_message_count(dir: &Path, id: &str) -> usize {
    read_persisted(&dir.join("data/sessions.json"))
        .and_then(|store| {
            store
                .sessions
                .into_iter()
                .find(|session| session.id == id)
                .map(|session| session.messages.len())
        })
        .unwrap_or(0)
}

fn reloaded_messages(state: &State, id: &str) -> Vec<Msg> {
    state
        .sessions
        .iter()
        .find(|session| session.id == id)
        .map(|session| session.messages.clone())
        .unwrap_or_default()
}

/// The legacy snapshot fixture loads unchanged and the first save migrates it to a journal
/// while keeping the snapshot bytes a legacy reader expects.
#[test]
fn legacy_v4_snapshot_loads_and_migrates_to_the_journal() {
    let dir = fresh_dir("journal-legacy");
    let data = dir.join("data");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::create_dir_all(&data);
    let fixture = LEGACY_V4.replace("<DIR>", &dir.display().to_string());
    fs::write(data.join("sessions.json"), &fixture).unwrap();
    let mut state = State::new_with_data_dir(data.clone());
    state.store.save_debounce = Duration::ZERO;
    assert_eq!(state.sessions.len(), 2);
    assert_eq!(state.sessions[0].title, "First");
    assert_eq!(
        state.sessions[1].parent_id.as_deref(),
        Some("s1-100-aaaaaa")
    );
    // The migrated state round-trips through the journal to the same snapshot bytes.
    state.save();
    let journal = fs::read_to_string(journal_path(&dir)).unwrap_or_default();
    assert!(journal.starts_with("{\"journal\":1,\"base\":"), "{journal}");
    let reloaded = State::new_with_data_dir(data.clone());
    assert_eq!(reloaded.sessions.len(), 2);
    assert_eq!(reloaded.sessions[1].title, "Second");
    assert_eq!(reloaded.sessions[0].messages[1].cached_tokens, 7);
    assert_eq!(reloaded.model, state.model);
    assert_eq!(reloaded.counter, 7);
    assert_eq!(reloaded.tabs().tabs, state.tabs().tabs);
    let saved = fs::read_to_string(data.join("sessions.json")).unwrap_or_default();
    let saved_json: serde_json::Value = serde_json::from_str(&saved).unwrap();
    let expected = serde_json::to_value(state.store_view(state.sessions.as_slice())).unwrap();
    assert_eq!(
        saved_json, expected,
        "the migrated snapshot lost or changed a field from the legacy fixture"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// One new message on a large store appends a small delta; the snapshot is not rewritten and a
/// fresh state sees the new message.
#[test]
fn one_message_on_a_large_store_appends_only_a_delta() {
    let (mut state, dir) = fresh_state("journal-large");
    state.sessions = vec![big_session("big", 10_000, 110)];
    state.active = 0;
    state.store.save_debounce = Duration::ZERO;
    state.save();
    let main_before = stored_len(&dir);
    let writes_before = state.store.save_stats.main_writes.get();
    let log_before = state.store.save_stats.log_bytes.get();
    assert!(main_before > 1_000_000, "snapshot is {main_before} bytes");
    state.sessions[0]
        .messages
        .push(Msg::assistant("one more message"));
    state.save();
    let delta = state.store.save_stats.log_bytes.get() - log_before;
    assert_eq!(
        state.store.save_stats.main_writes.get(),
        writes_before,
        "the snapshot was rewritten"
    );
    assert_eq!(stored_len(&dir), main_before, "sessions.json changed size");
    assert!(delta < 8 * 1024, "journal delta wrote {delta} bytes");
    let raw = fs::read_to_string(dir.join("data/sessions.json")).unwrap_or_default();
    assert!(
        !raw.contains("one more message"),
        "the snapshot was rewritten with the new message"
    );
    let reloaded = reload(&dir);
    let messages = reloaded_messages(&reloaded, "big");
    assert_eq!(messages.len(), 10_001);
    assert_eq!(
        messages.last().map(|m| m.text.as_str()),
        Some("one more message")
    );
    assert_eq!(stored_message_count(&dir, "big"), 10_001);
    let _ = fs::remove_dir_all(&dir);
}

/// Appends, edits of the last message, rewinds, new sessions and deletes all replay correctly
/// from patches over the snapshot.
#[test]
fn journal_patches_cover_append_edit_rewind_add_and_delete() {
    let (mut state, dir) = fresh_state("journal-patches");
    state.sessions = vec![big_session("big", 3_000, 120)];
    state.active = 0;
    state.store.save_debounce = Duration::ZERO;
    state.save();
    let main_before = stored_len(&dir);
    // Append.
    state.sessions[0].messages.push(Msg::user("appended"));
    state.save();
    // Edit the last message in place.
    if let Some(last) = state.sessions[0].messages.last_mut() {
        last.text.push_str(" and edited");
    }
    state.sessions[0].title = "Renamed".into();
    state.save();
    // Rewind to a prefix.
    state.sessions[0].messages.truncate(1_500);
    state.save();
    let reloaded = reload(&dir);
    let messages = reloaded_messages(&reloaded, "big");
    assert_eq!(messages.len(), 1_500);
    assert_eq!(reloaded.sessions[0].title, "Renamed");
    assert_eq!(stored_len(&dir), main_before, "snapshot rewritten");
    // Add and delete sessions in the journal.
    state.new_session();
    let new_id = state.sessions[state.active_index()].id.clone();
    let active = state.active_index();
    state.sessions[active].title = "Added".into();
    state.sessions[active].messages.push(Msg::user("new"));
    state.save();
    let reloaded = reload(&dir);
    assert!(reloaded.sessions.iter().any(|s| s.id == new_id));
    state.sessions.retain(|s| s.id != new_id);
    state.active = 0;
    state.save();
    let reloaded = reload(&dir);
    assert!(!reloaded.sessions.iter().any(|s| s.id == new_id));
    assert_eq!(reloaded.sessions.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

/// A torn last journal line is skipped, keeping every complete delta before it.
#[test]
fn a_torn_journal_tail_keeps_the_last_good_state() {
    let (mut state, dir) = fresh_state("journal-torn");
    state.sessions = vec![big_session("big", 4_000, 110)];
    state.active = 0;
    state.store.save_debounce = Duration::ZERO;
    state.save();
    state.sessions[0].messages.push(Msg::user("kept delta"));
    state.save();
    let path = journal_path(&dir);
    let mut log = fs::read(&path).unwrap();
    log.extend_from_slice(b"{\"version\":4,\"ts\":9,\"delta\":{\"upsert\":[{\"id\":");
    fs::write(&path, log).unwrap();
    let reloaded = reload(&dir);
    let messages = reloaded_messages(&reloaded, "big");
    assert_eq!(messages.len(), 4_001);
    assert_eq!(messages.last().map(|m| m.text.as_str()), Some("kept delta"));
    let _ = fs::remove_dir_all(&dir);
}

/// When the snapshot on disk is an older copy than the journal header names, the journal's own
/// checkpoint recovers the newer state instead of applying deltas to the wrong base.
#[test]
fn a_journal_for_another_snapshot_recovers_from_its_checkpoint() {
    let (mut state, dir) = fresh_state("journal-mismatch");
    state.sessions = vec![big_session("big", 4_000, 110)];
    state.active = 0;
    state.store.save_debounce = Duration::ZERO;
    state.save();
    let old_snapshot = fs::read(dir.join("data/sessions.json")).unwrap();
    state.sessions[0].messages.push(Msg::user("newer than old"));
    state.save();
    fs::write(dir.join("data/sessions.json"), old_snapshot).unwrap();
    let reloaded = reload(&dir);
    let messages = reloaded_messages(&reloaded, "big");
    assert_eq!(messages.len(), 4_001);
    assert_eq!(
        messages.last().map(|m| m.text.as_str()),
        Some("newer than old")
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A damaged snapshot recovers from the journal checkpoint and deltas, with the damaged file
/// quarantined.
#[test]
fn a_damaged_snapshot_recovers_large_deltas_from_the_journal() {
    let (mut state, dir) = fresh_state("journal-damaged");
    state.sessions = vec![big_session("big", 4_000, 110)];
    state.active = 0;
    state.store.save_debounce = Duration::ZERO;
    state.save();
    state.sessions[0].messages.push(Msg::user("after snapshot"));
    state.save();
    fs::write(dir.join("data/sessions.json"), "{broken").unwrap();
    let reloaded = reload(&dir);
    let messages = reloaded_messages(&reloaded, "big");
    assert!(messages.len() >= 4_001, "{}", messages.len());
    assert!(
        messages.iter().any(|m| m.text == "after snapshot"),
        "the delta after the checkpoint was lost"
    );
    let quarantined = fs::read_dir(dir.join("data"))
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().contains(".corrupt-"))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(quarantined, 1);
    let _ = fs::remove_dir_all(&dir);
}

/// A small store still compacts per save; a large store compacts after enough delta bytes and then
/// starts a fresh journal bound to the new snapshot.
#[test]
fn large_delta_volume_compacts_the_journal() {
    let (mut state, dir) = fresh_state("journal-compact");
    state.sessions = vec![big_session("big", 10_000, 110)];
    state.active = 0;
    state.store.save_debounce = Duration::ZERO;
    state.save();
    let writes_before = state.store.save_stats.main_writes.get();
    let mut compacted = false;
    for turn in 0..40 {
        let text = "x".repeat(200_000);
        state.sessions[0]
            .messages
            .push(Msg::user(format!("{turn} {text}")));
        state.save();
        if state.store.save_stats.main_writes.get() > writes_before {
            compacted = true;
            break;
        }
    }
    assert!(compacted, "large delta volume never compacted");
    let reloaded = reload(&dir);
    let messages = reloaded_messages(&reloaded, "big");
    assert!(messages.len() > 10_000);
    assert_eq!(messages.last().map(|m| m.text.len()), Some(200_003));
    let log = fs::read_to_string(journal_path(&dir)).unwrap_or_default();
    assert!(log.starts_with("{\"journal\":1,\"base\":"), "{log:.80}");
    let _ = fs::remove_dir_all(&dir);
}

/// One-message save cost at 50,000 messages (`--release --ignored --nocapture`).
#[test]
#[ignore = "benchmark: run with --release --ignored --nocapture"]
fn bench_incremental_save_at_50k_messages() {
    let (mut state, dir) = fresh_state("journal-bench-50k");
    state.sessions = vec![big_session("big", 50_000, 400)];
    state.active = 0;
    state.store.save_debounce = Duration::ZERO;
    let t = Instant::now();
    state.save();
    let first = t.elapsed();

    let main0 = state.store.save_stats.main_bytes.get();
    let log0 = state.store.save_stats.log_bytes.get();
    let mut incremental = Vec::new();
    for turn in 0..8 {
        state.sessions[0]
            .messages
            .push(Msg::assistant(format!("reply {turn} {}", "y".repeat(200))));
        let t = Instant::now();
        state.save();
        incremental.push(t.elapsed());
    }
    let main_delta = state.store.save_stats.main_bytes.get() - main0;
    let log_delta = state.store.save_stats.log_bytes.get() - log0;

    // A forced full compaction (snapshot plus journal checkpoint) on the same state.
    state.store.log_checkpoint_due.set(true);
    state.store.save_debounce = Duration::ZERO;
    let t = Instant::now();
    state.save();
    let full = t.elapsed();
    let mut sorted = incremental.clone();
    sorted.sort();
    let median = sorted[sorted.len() / 2];
    println!(
        "50k x 400 B: snapshot_bytes={} first_save={first:?} incremental_median={median:?} incremental_max={:?} incremental_bytes main={} log={} full_compaction={full:?}",
        stored_len(&dir),
        incremental.iter().max().copied().unwrap_or_default(),
        main_delta,
        log_delta,
    );
    let _ = fs::remove_dir_all(&dir);
}
