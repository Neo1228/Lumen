//! What a state costs the machine it is made on, held to fixed numbers. Programs started for the
//! folder of the test binary and files written for states that nothing reads back were most of
//! what this crate's tests did on disk.

use lumen_common::fs_atomic::files_written_for_tests;
use lumen_common::proc::login_env::commands_made_for_tests;
use lumen_common::testutil::{rerun_with_env, short_temp_dir, wait_for};

use crate::State;

/// macOS asks `df` whether a folder it starts to watch is on a network drive.
const WATCH_PROBE: u64 = if cfg!(target_os = "macos") { 1 } else { 0 };
/// The name of the computer, asked of `scutil` or `hostname`, and the watch of the first folder.
const HOST_READS: u64 = 1 + WATCH_PROBE;

/// Make a state, let its background work end and let it go: the commands it made and the files
/// it wrote meanwhile.
fn cost(make: impl FnOnce() -> State) -> (u64, u64) {
    let before = (commands_made_for_tests(), files_written_for_tests());
    let mut state = make();
    wait_for("the background work of the state", || {
        state.tick();
        !state.has_pending_io()
    });
    drop(state);
    (
        commands_made_for_tests() - before.0,
        files_written_for_tests() - before.1,
    )
}

#[test]
fn a_state_runs_no_git_where_no_repository_of_its_own_is() {
    // In a process of its own, where the counts are those of this test alone.
    if rerun_with_env(
        module_path!(),
        "a_state_runs_no_git_where_no_repository_of_its_own_is",
        &[],
    ) {
        return;
    }
    let dir = short_temp_dir();
    // The folder of this crate, where the test binary starts: the checkout is not the test's.
    let (commands, files) = cost(|| State::new_with_data_dir(dir.join("launch")));
    println!("in the launch folder: {commands} commands, {files} files");
    assert!(commands <= HOST_READS, "{commands} commands");
    // Store, journal, phone snapshot (two files), draft, agent tools, setup guide, and the
    // window list when it comes and when it goes.
    assert!(files <= 9, "{files} files");
    // A folder of the test's own with no repository around it.
    let plain = dir.join("plain");
    std::fs::create_dir_all(&plain).expect("a folder");
    let (commands, _) = cost(|| {
        let mut state = State::new_with_data_dir(dir.join("plain-data"));
        state.set_workspace(&plain);
        state
    });
    println!("in a plain folder: {commands} commands");
    assert!(commands <= HOST_READS + WATCH_PROBE, "{commands} commands");
}

#[test]
fn an_unsaved_state_writes_no_store_snapshot_or_draft() {
    if rerun_with_env(
        module_path!(),
        "an_unsaved_state_writes_no_store_snapshot_or_draft",
        &[],
    ) {
        return;
    }
    let dir = short_temp_dir();
    let kept = [
        lumen_core::paths::SESSIONS_FILE,
        lumen_core::paths::SESSIONS_LOG_FILE,
        lumen_core::paths::COMPANION_STATE_FILE,
        "draft.json",
    ];
    let work = |state: &mut State| {
        state.insert_draft("not sent");
        state.new_session();
        state.save();
        state.save_draft();
    };
    let saved = dir.join("saved");
    cost(|| {
        let mut state = State::new_with_data_dir(saved.clone());
        work(&mut state);
        state
    });
    for name in kept {
        assert!(saved.join(name).is_file(), "{name} of a state that saves");
    }
    let unsaved = dir.join("unsaved");
    let (_, files) = cost(|| {
        let mut state = State::unsaved(|| State::new_with_data_dir(unsaved.clone()));
        work(&mut state);
        assert_eq!(state.chats.sessions.len(), 2, "the work itself is done");
        // Nor does a save stay pending the way the desktop defers one.
        state.defer_saves();
        state.save();
        assert!(!state.save_pending());
        state
    });
    for name in kept {
        assert!(!unsaved.join(name).exists(), "{name} of an unsaved state");
    }
    // Agent tools, the setup guide and the window list (twice) are not the store's.
    assert!(files <= 4, "{files} files");
    // The next state on this thread saves again.
    let next = dir.join("next");
    cost(|| State::new_with_data_dir(next.clone()));
    assert!(next.join(lumen_core::paths::SESSIONS_FILE).is_file());
}

#[test]
fn the_computer_name_is_asked_once_however_many_states_tick() {
    if rerun_with_env(
        module_path!(),
        "the_computer_name_is_asked_once_however_many_states_tick",
        &[],
    ) {
        return;
    }
    let dir = short_temp_dir();
    let (first, _) = cost(|| State::new_with_data_dir(dir.join("one")));
    let (second, _) = cost(|| State::new_with_data_dir(dir.join("two")));
    println!("first state: {first} commands, second: {second}");
    assert_eq!(second, WATCH_PROBE);
}
