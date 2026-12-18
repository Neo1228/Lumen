//! Restoring the last terminal's scrollback reads and rewrites the terminal store (and probes a
//! daemon socket): it runs on a worker and is applied from `tick`, never on the UI thread.

use std::time::{Duration, Instant};

use lumen_core::jobs::JobPoll;
use lumen_terminal::terminal_store::{self, LiveTerminal};

use super::support::*;
use crate::*;

fn seed_store(state: &State) {
    let mut store = terminal_store::TerminalStore::default();
    let lines = vec!["$ ls".to_owned(), "file.txt".to_owned()];
    terminal_store::upsert_live(
        &mut store,
        LiveTerminal {
            tab_id: "main",
            cwd: "/tmp",
            rows: 24,
            cols: 80,
            lines: &lines,
            cursor: (1, 0),
            pid: None,
            now_unix: 1,
        },
    );
    terminal_store::save(&store, &state.data_dir).expect("save terminal store");
}

fn gated_state(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    // State startup already spawned a real restore job on the same data dir; let it finish
    // before seeding the store, or it can overwrite the seeded snapshot after a restart.
    if let Some(job) = state.term.restore_job.take() {
        let deadline = Instant::now() + Duration::from_secs(10);
        while matches!(job.poll(), JobPoll::Pending) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    state.term.restored = None;
    seed_store(&state);
    state.term.restorer = gated_restore;
    (state, dir)
}

#[test]
fn refresh_does_not_wait_for_the_terminal_store() {
    let (mut state, _dir) = gated_state("tr-gated");
    state.refresh_runtime_extensions();
    assert!(state.term.restored.is_none(), "restore must not run inline");
    assert!(state.term.restore_job.is_some());
    assert!(state.has_pending_io());
    state.tick();
    assert!(state.term.restored.is_none(), "still gated");
    release(&state.data_dir);
    wait_for(&mut state, |s| s.term.restored.is_some());
    assert!(state.term.restore_job.is_none());
    let (lines, ..) = state.terminal_screen().expect("restored screen");
    assert_eq!(lines, ["$ ls", "file.txt"]);
    // The tree's git status read may still be in flight: it is real pending work, so wait for it.
    wait_for(&mut state, |s| !s.has_pending_io());
}

#[test]
fn a_late_restore_never_replaces_a_live_terminal() {
    let (mut state, _dir) = gated_state("tr-late");
    state.refresh_runtime_extensions();
    state.open_terminal();
    assert!(state.term.session.is_some());
    assert!(
        state.term.restore_job.is_none(),
        "starting a shell cancels the restore"
    );
    release(&state.data_dir);
    // Wait for the worker to finish after the release: its late snapshot is then ignored, not
    // merely not yet delivered.
    assert!(wait_until(|| state
        .data_dir
        .join("restore-finished")
        .exists()));
    state.tick();
    assert!(state.term.restored.is_none());
    assert!(state.term.session.is_some(), "the running shell stays");
    state.terminal_restart();
}

#[test]
fn snapshots_wait_while_a_restore_is_rewriting_the_store() {
    let (mut state, _dir) = gated_state("tr-race");
    state.refresh_runtime_extensions();
    state.term.dirty = true;
    state.term.last_save = 0;
    state.persist_terminal_snapshot(24, 80, 100);
    assert!(state.term.dirty, "no snapshot write while the restore runs");
    release(&state.data_dir);
    wait_for(&mut state, |s| s.term.restore_job.is_none());
}

#[test]
fn a_second_refresh_keeps_the_running_restore() {
    let (mut state, _dir) = gated_state("tr-twice");
    state.refresh_runtime_extensions();
    state.refresh_runtime_extensions();
    release(&state.data_dir);
    wait_for(&mut state, |s| s.term.restored.is_some());
}

#[test]
fn startup_restores_the_snapshot_after_the_first_ticks() {
    let (state, dir) = gated_state("tr-startup");
    release(&state.data_dir);
    drop(state);
    let mut reopened = reload(&dir);
    wait_for(&mut reopened, |s| s.term.restored.is_some());
}
