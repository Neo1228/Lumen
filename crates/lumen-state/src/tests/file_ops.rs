//! `/rm` goes to the Trash first and is undoable; permanent deletes and copies are cancellable
//! jobs off the UI thread. Driven through the slash commands the menu rows send.

use std::fs;

use super::support::*;

#[test]
fn rm_moves_to_the_trash_and_undelete_brings_it_back() {
    let (mut state, _dir) = fresh_state("rm-trash");
    fs::write(state.cwd.join("notes.txt"), "keep me").unwrap();
    state.handle_command("/rm notes.txt");
    settle(&mut state);
    assert!(!state.cwd.join("notes.txt").exists());
    assert!(state.status.contains("Trash"), "{}", state.status);
    let trash = state.trash_dir.clone().unwrap();
    assert_eq!(
        fs::read_to_string(trash.join("notes.txt")).unwrap(),
        "keep me"
    );
    state.handle_command("/undelete");
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(state.cwd.join("notes.txt")).unwrap(),
        "keep me"
    );
    state.handle_command("/undelete");
    assert_eq!(state.status, "Nothing to restore");
}

#[test]
fn a_folder_with_content_needs_dash_r_and_then_goes_to_the_trash_whole() {
    let (mut state, _dir) = fresh_state("rm-folder");
    fs::create_dir_all(state.cwd.join("proj/src")).unwrap();
    fs::write(state.cwd.join("proj/src/a.rs"), "a").unwrap();
    state.handle_command("/rm proj");
    settle(&mut state);
    assert!(state.cwd.join("proj").exists(), "no -r, nothing happens");
    assert!(state.status.contains("-r"), "{}", state.status);
    state.handle_command("/rm -r proj");
    settle(&mut state);
    assert!(!state.cwd.join("proj").exists());
    state.handle_command("/undelete");
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(state.cwd.join("proj/src/a.rs")).unwrap(),
        "a"
    );
}

#[test]
fn without_a_trash_the_second_rm_deletes_for_good_as_a_job() {
    let (mut state, _dir) = fresh_state("rm-no-trash");
    state.trash_dir = None;
    fs::create_dir_all(state.cwd.join("big")).unwrap();
    for n in 0..30 {
        fs::write(state.cwd.join(format!("big/f{n}")), "x").unwrap();
    }
    state.handle_command("/rm -r big");
    settle(&mut state);
    assert!(state.cwd.join("big").exists(), "the first /rm only asks");
    assert!(state.status.contains("permanently"), "{}", state.status);
    state.handle_command("/rm -r big");
    assert!(state.has_pending_io() || !state.cwd.join("big").exists());
    assert!(wait_until(|| {
        state.tick();
        !state.cwd.join("big").exists() && !state.has_pending_io()
    }));
    assert_eq!(state.status, "Deleted big");
    // A different path does not ride on the earlier confirmation.
    fs::write(state.cwd.join("other"), "x").unwrap();
    state.handle_command("/rm other");
    settle(&mut state);
    assert!(state.cwd.join("other").exists());
}

#[test]
fn duplicating_a_folder_copies_it_in_the_background() {
    let (mut state, _dir) = fresh_state("dup-folder");
    fs::create_dir_all(state.cwd.join("src/deep")).unwrap();
    fs::write(state.cwd.join("src/deep/a.txt"), "a").unwrap();
    state.duplicate_path("src");
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io()
    }));
    assert_eq!(
        fs::read_to_string(state.cwd.join("src copy/deep/a.txt")).unwrap(),
        "a"
    );
    assert!(
        state.status.starts_with("Duplicated to"),
        "{}",
        state.status
    );
}

#[test]
fn cancel_stops_a_running_job_and_says_so() {
    let (mut state, _dir) = fresh_state("cancel-job");
    state.handle_command("/cancel");
    assert_eq!(state.status, "Nothing to cancel");
    fs::create_dir_all(state.cwd.join("tree")).unwrap();
    // Enough files for a copy job to be in flight when the cancel arrives, few enough that
    // creating them stays cheap on a loaded disk.
    for n in 0..400 {
        fs::write(state.cwd.join(format!("tree/f{n}")), "x").unwrap();
    }
    state.duplicate_path("tree");
    // The free name is found on a worker first; the copy job starts on a later tick.
    assert!(wait_until(|| {
        state.tick();
        state.cancel_file_jobs()
    }));
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io()
    }));
    // A fast machine may finish before the flag is seen; either way nothing half-made is left.
    let copy = state.cwd.join("tree copy");
    if state.status.starts_with("Cancelled") {
        assert!(!copy.exists(), "a cancelled copy cleans up");
    } else {
        assert!(copy.join("f399").exists(), "{}", state.status);
    }
}
