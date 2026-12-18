//! Write amplification of `State::save` on a ~5 MB transcript store.

use std::fs;
use std::time::{Duration, Instant};

use super::support::*;
use crate::*;

const TURNS: usize = 20;

/// ~5 MB over 20 sessions; every "turn" appends one reply to the first session.
fn five_megabyte_state(tag: &str) -> (State, TestDir) {
    big_state(tag, 20, 170, 1500)
}

fn store_bytes(dir: &Path) -> u64 {
    fs::metadata(dir.join("data").join("sessions.json")).map_or(0, |m| m.len())
}

#[test]
fn turn_saves_do_not_rewrite_the_whole_log() {
    let (mut state, dir) = five_megabyte_state("save-amp");
    // Steady state: this process has already written a checkpoint of the full store.
    state.store.last_log_append.set(None);
    state.store.log_checkpoint_due.set(true);
    state.save();
    let store = store_bytes(&dir);
    assert!(store > 4_000_000, "store is {store} bytes");
    let (main0, log0) = (
        state.store.save_stats.main_bytes.get(),
        state.store.save_stats.log_bytes.get(),
    );
    let mut slowest = Duration::ZERO;
    let started = Instant::now();
    for turn in 0..TURNS {
        state.sessions[0]
            .messages
            .push(Msg::assistant(format!("reply {turn} {}", "x".repeat(600))));
        // Pretend the 10 s log rate limit elapsed: sustained use appends on every save.
        state.store.last_log_append.set(None);
        let t = Instant::now();
        state.save();
        slowest = slowest.max(t.elapsed());
    }
    let per_save = started.elapsed() / TURNS as u32;
    let main = state.store.save_stats.main_bytes.get() - main0;
    let log = state.store.save_stats.log_bytes.get() - log0;
    println!(
        "store={}KB per_save={per_save:?} slowest={slowest:?} main_written={}KB log_written={}KB log_appends={} serializations={}",
        store / 1024,
        main / 1024,
        log / 1024,
        state.store.save_stats.log_appends.get(),
        state.store.save_stats.session_serializations.get(),
    );
    // One changed session (~5% of the store) per turn instead of the whole store.
    assert!(
        log < store * 3 / 2,
        "log wrote {log} bytes for {TURNS} one-message turns on a {store} byte store"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A burst of save requests is one write, flushed by the tick after the debounce or on drop.
#[test]
fn debounced_saves_coalesce_into_one_write() {
    let (mut state, dir) = fresh_state("save-debounce");
    state.save();
    let writes0 = state.store.save_stats.main_writes.get();
    let requests0 = state.store.save_stats.requests.get();
    state.store.save_debounce = Duration::from_millis(60);
    state.store.clock.freeze();
    for turn in 0..20 {
        state.sessions[0]
            .messages
            .push(Msg::user(format!("burst {turn}")));
        state.save();
    }
    assert_eq!(state.store.save_stats.requests.get() - requests0, 20);
    assert!(state.save_pending());
    assert_eq!(
        state.store.save_stats.main_writes.get(),
        writes0,
        "nothing written inside the window"
    );
    state.store.clock.advance(Duration::from_millis(59));
    state.tick();
    assert!(state.save_pending(), "tick inside the window keeps waiting");
    assert_eq!(state.store.save_stats.main_writes.get(), writes0);
    state.store.clock.advance(Duration::from_millis(1));
    state.tick();
    assert!(!state.save_pending());
    // The write itself runs on the writer thread; its result lands on a later tick.
    assert!(wait_until(|| {
        state.tick();
        state.store.save_stats.main_writes.get() > writes0
    }));
    assert_eq!(
        state.store.save_stats.main_writes.get(),
        writes0 + 1,
        "20 requests, one write"
    );
    let reloaded = reload(&dir);
    assert_eq!(
        reloaded.sessions[0].messages.len(),
        state.sessions[0].messages.len()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pending_save_is_written_when_the_state_is_dropped() {
    let (mut state, dir) = fresh_state("save-drop");
    state.store.save_debounce = Duration::from_secs(60);
    state.sessions[0].messages.push(Msg::user("only on drop"));
    state.save();
    assert!(state.save_pending());
    drop(state);
    let reloaded = reload(&dir);
    assert!(
        reloaded.sessions[0]
            .messages
            .iter()
            .any(|m| m.text == "only on drop"),
        "drop must flush the debounced save"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Streaming a reply into one transcript must re-encode only that session.
#[test]
fn only_the_changed_session_is_re_encoded() {
    let (mut state, dir) = five_megabyte_state("save-one");
    state.save();
    let encoded0 = state.store.save_stats.session_serializations.get();
    state.sessions[3]
        .messages
        .push(Msg::assistant("x".repeat(10)));
    state.save();
    assert_eq!(
        state.store.save_stats.session_serializations.get() - encoded0,
        1
    );
    // A same-length edit in the middle of a long text is still noticed.
    let at = state.sessions[5].messages[10].text.len() / 2;
    state.sessions[5].messages[10]
        .text
        .replace_range(at..at + 1, "#");
    state.save();
    assert_eq!(
        state.store.save_stats.session_serializations.get() - encoded0,
        2
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A corrupt store is rebuilt from the checkpoint plus the deltas written after it.
#[test]
fn log_deltas_rebuild_the_latest_transcripts_after_store_corruption() {
    let (mut state, dir) = fresh_state("log-delta-recovery");
    state.sessions[0].messages.push(Msg::user("first"));
    state.save();
    state.new_session();
    state.sessions[0].messages.push(Msg::assistant("second"));
    state.save();
    let titles: Vec<String> = state.sessions.iter().map(|s| s.id.clone()).collect();
    let log = fs::read_to_string(dir.join("data").join("sessions.log.jsonl")).unwrap_or_default();
    assert!(
        log.contains("\"delta\""),
        "expected delta records in the log"
    );
    fs::write(dir.join("data").join("sessions.json"), "{broken").ok();
    let recovered = reload(&dir);
    let ids: Vec<String> = recovered.sessions.iter().map(|s| s.id.clone()).collect();
    assert_eq!(ids, titles);
    let texts: Vec<&str> = recovered
        .sessions
        .iter()
        .flat_map(|s| s.messages.iter().map(|m| m.text.as_str()))
        .collect();
    assert!(
        texts.contains(&"first") && texts.contains(&"second"),
        "{texts:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}
