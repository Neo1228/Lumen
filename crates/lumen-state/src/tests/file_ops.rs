//! `/rm` goes to the Trash first and is undoable; permanent deletes and copies are cancellable
//! jobs off the UI thread. Driven through the slash commands the menu rows send.

use super::support::*;
use crate::*;
use std::fs;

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

#[test]
fn file_operations_stay_inside_the_workspace() {
    let (mut state, dir) = fresh_state("r7-fileops");
    let ws = dir.join("workspace");
    state.handle_command("/newfile notes/a.txt");
    settle(&mut state);
    assert!(ws.join("notes/a.txt").is_file());
    state.handle_command("/newfile notes/a.txt");
    settle(&mut state);
    assert!(state.status.contains("already exists"), "{}", state.status);
    state.handle_command("/mv notes/a.txt notes/b.txt");
    settle(&mut state);
    assert!(ws.join("notes/b.txt").is_file() && !ws.join("notes/a.txt").exists());
    state.run_menu_action(MenuAction::DuplicateFile("notes/b.txt".into()));
    assert!(wait_until(|| {
        state.tick();
        !state.has_pending_io()
    }));
    assert!(ws.join("notes/b copy.txt").is_file());
    state.handle_command("/rm notes");
    settle(&mut state);
    assert!(ws.join("notes").is_dir(), "non-empty folder needs -r");
    state.handle_command("/rm -r notes");
    settle(&mut state);
    assert!(!ws.join("notes").exists());
    state.handle_command("/rm ../outside");
    settle(&mut state);
    assert!(
        state.status.contains("inside the workspace"),
        "{}",
        state.status
    );
    state.handle_command("/mv a /etc/x");
    settle(&mut state);
    assert!(
        state.status.contains("inside the workspace"),
        "{}",
        state.status
    );
    state.run_menu_action(MenuAction::DeletePath {
        path: "x.txt".into(),
        is_dir: false,
    });
    assert_eq!(state.composer.draft, "/rm x.txt");
    let _ = fs::remove_dir_all(&dir);
}
