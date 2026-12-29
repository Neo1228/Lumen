//! `/rm` goes to the Trash first and is undoable; permanent deletes and copies are cancellable
//! jobs off the UI thread. Driven through the slash commands the menu rows send.

use std::fs;

use super::support::*;

#[test]
fn rm_moves_to_the_trash_and_undelete_brings_it_back() {
    let (mut state, _dir) = fresh_state("rm-trash");
    fs::write(state.ws.cwd.join("notes.txt"), "keep me").unwrap();
    state.handle_command("/rm notes.txt");
    settle(&mut state);
    assert!(!state.ws.cwd.join("notes.txt").exists());
    assert!(state.status.contains("Trash"), "{}", state.status);
    let trash = state.files.trash_dir.clone().unwrap();
    assert_eq!(
        fs::read_to_string(trash.join("notes.txt")).unwrap(),
        "keep me"
    );
    state.handle_command("/undelete");
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(state.ws.cwd.join("notes.txt")).unwrap(),
        "keep me"
    );
    state.handle_command("/undelete");
    assert_eq!(state.status, "Nothing to restore");
}

#[test]
fn a_folder_with_content_needs_dash_r_and_then_goes_to_the_trash_whole() {
    let (mut state, _dir) = fresh_state("rm-folder");
    fs::create_dir_all(state.ws.cwd.join("proj/src")).unwrap();
    fs::write(state.ws.cwd.join("proj/src/a.rs"), "a").unwrap();
    state.handle_command("/rm proj");
    settle(&mut state);
    assert!(state.ws.cwd.join("proj").exists(), "no -r, nothing happens");
    assert!(state.status.contains("-r"), "{}", state.status);
    state.handle_command("/rm -r proj");
    settle(&mut state);
    assert!(!state.ws.cwd.join("proj").exists());
    state.handle_command("/undelete");
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(state.ws.cwd.join("proj/src/a.rs")).unwrap(),
        "a"
    );
}
