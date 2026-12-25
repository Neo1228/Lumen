//! The desktop save never waits for the store lock or the disk on the UI thread: it retries a busy
//! lock, writes on a worker, coalesces bursts, surfaces failures and merges a store another process
//! wrote first.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use lumen_core::fsutil::FileLock;

use super::support::*;
use crate::*;

fn desktop_state(tag: &str) -> (State, TestDir) {
    let dir = fresh_dir(tag);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.store.save_debounce = Duration::from_millis(1);
    (state, dir)
}

fn stored_titles(dir: &Path) -> Vec<String> {
    let text = fs::read_to_string(dir.join("data/sessions.json")).unwrap_or_default();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    json["sessions"]
        .as_array()
        .map(|sessions| {
            sessions
                .iter()
                .filter_map(|s| s["title"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn settle(state: &mut State) -> bool {
    wait_until(|| {
        state.tick();
        *state.save_status() == SaveStatus::Idle && !state.save_pending()
    })
}

#[test]
fn a_busy_store_lock_never_stalls_the_ui_thread_and_the_save_lands_when_it_frees() {
    let (mut state, dir) = desktop_state("sw-lock");
    let lock = FileLock::acquire(&dir.join("data/sessions.lock"), Duration::from_secs(1)).unwrap();
    state.handle_command("/rename Held");
    let started = Instant::now();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(3));
        state.tick();
    }
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the UI thread waited on the lock"
    );
    assert_eq!(*state.save_status(), SaveStatus::Waiting);
    assert!(!stored_titles(&dir).contains(&"Held".to_owned()));
    drop(lock);
    assert!(settle(&mut state));
    assert!(stored_titles(&dir).contains(&"Held".to_owned()));
}

#[test]
fn a_failing_write_is_shown_and_retried_until_it_works() {
    let (mut state, dir) = desktop_state("sw-fail");
    let store = dir.join("data/sessions.json");
    let _ = fs::remove_file(&store);
    // A directory where the file goes: the final rename cannot succeed.
    fs::create_dir_all(&store).unwrap();
    state.handle_command("/rename Retry");
    assert!(wait_until(|| {
        state.tick();
        matches!(state.save_status(), SaveStatus::Failed(_))
    }));
    assert!(
        state.status.starts_with("Could not save"),
        "{}",
        state.status
    );
    fs::remove_dir_all(&store).unwrap();
    assert!(settle(&mut state), "the write is retried");
    assert!(stored_titles(&dir).contains(&"Retry".to_owned()));
    assert_eq!(state.status, "Saved");
}

#[test]
fn a_store_another_process_wrote_first_is_merged_not_overwritten() {
    let (mut desktop, dir) = desktop_state("sw-stale");
    assert!(settle(&mut desktop));
    let data = dir.join("data");
    let mut other = State::new_with_data_dir(data);
    other.new_session();
    other.handle_command("/rename FromOther");
    other.flush_saves();
    desktop.handle_command("/rename FromDesktop");
    assert!(settle(&mut desktop));
    let titles = stored_titles(&dir);
    assert!(titles.contains(&"FromOther".to_owned()), "{titles:?}");
    assert!(titles.contains(&"FromDesktop".to_owned()), "{titles:?}");
}

fn draft_on_disk(dir: &Path) -> String {
    let text = fs::read_to_string(dir.join("data/draft.json")).unwrap_or_default();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    json["draft"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn a_deferred_save_writes_the_draft_off_thread_and_loses_nothing() {
    let (mut state, dir) = desktop_state("sw-draft");
    // With the store already written, a draft-only save queues no store write, so only the
    // draft write itself can hold the next save back.
    state.save_now();
    assert!(settle(&mut state));
    lumen_core::jobs::set_worker_start_delay(Duration::from_millis(200));
    state.insert_draft("first");
    state.save_now();
    // A newer draft while the first write is still in flight: it must not be dropped, and the
    // older one must not land after it.
    state.insert_draft(" second");
    state.save_now();
    lumen_core::jobs::set_worker_start_delay(Duration::ZERO);
    assert!(wait_until(|| {
        state.tick();
        !state.save_pending() && state.store.draft_write.borrow().is_none()
    }));
    assert_eq!(draft_on_disk(&dir), "first second");
}

#[test]
fn exit_waits_for_the_draft_write_of_a_deferred_save() {
    let (mut state, dir) = desktop_state("sw-draft-exit");
    state.insert_draft("kept");
    state.save_now();
    state.flush_saves();
    assert_eq!(draft_on_disk(&dir), "kept");
    state.insert_draft(" and more");
    drop(state);
    assert_eq!(draft_on_disk(&dir), "kept and more");
}
