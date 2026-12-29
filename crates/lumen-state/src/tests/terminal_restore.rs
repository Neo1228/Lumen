//! Restoring the last terminal's scrollback reads and rewrites the terminal store (and probes a
//! daemon socket): it runs on a worker and is applied from `tick`, never on the UI thread.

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
            remote: None,
            agent: None,
        },
    );
    terminal_store::save(&store, &state.host.data_dir).expect("save terminal store");
}

fn gated_state(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    // State startup already spawned a real restore job on the same data dir; let it finish
    // before seeding the store, or it can overwrite the seeded snapshot after a restart.
    if let Some(job) = state.terms.term.restore_job.take() {
        lumen_common::testutil::wait_for("the startup restore job", || {
            !matches!(job.poll(), JobPoll::Pending)
        });
    }
    state.terms.term.restored = None;
    seed_store(&state);
    state.terms.term.restorer = gated_restore;
    (state, dir)
}

#[test]
fn a_late_restore_never_replaces_a_live_terminal() {
    let (mut state, _dir) = gated_state("tr-late");
    state.refresh_runtime_extensions();
    state.open_terminal();
    assert!(state.terms.term.session.is_some());
    assert!(
        state.terms.term.restore_job.is_none(),
        "starting a shell cancels the restore"
    );
    release(&state.host.data_dir);
    // Wait for the worker to finish after the release: its late snapshot is then ignored, not
    // merely not yet delivered.
    assert!(wait_until(|| state
        .host
        .data_dir
        .join("restore-finished")
        .exists()));
    state.tick();
    assert!(state.terms.term.restored.is_none());
    assert!(
        state.terms.term.session.is_some(),
        "the running shell stays"
    );
    state.terminal_restart();
}

#[test]
fn snapshots_wait_while_a_restore_is_rewriting_the_store() {
    let (mut state, _dir) = gated_state("tr-race");
    state.refresh_runtime_extensions();
    state.terms.term.dirty = true;
    state.terms.term.last_save = 0;
    state.persist_terminal_snapshot(24, 80, 100);
    assert!(
        state.terms.term.dirty,
        "no snapshot write while the restore runs"
    );
    release(&state.host.data_dir);
    wait_for(&mut state, |s| s.terms.term.restore_job.is_none());
}
