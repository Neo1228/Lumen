//! Resting tabs: auto-save of a dirty background buffer and following external disk changes.

use std::fs;
use std::time::Duration;

use crate::tests::support::*;

fn two_tabs(tag: &str) -> (crate::State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let workspace = dir.join("workspace");
    fs::write(workspace.join("a.txt"), "alpha\n").expect("a");
    fs::write(workspace.join("b.txt"), "beta\n").expect("b");
    state.open_file("a.txt");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "a.txt")
    });
    state.open_file("b.txt");
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    state.switch_editor_tab(0);
    state.enter_edit_mode();
    state.handle_key(lumen_input::KeyInput::Text("X".into()));
    state.switch_editor_tab(1);
    assert!(state.editor_tabs()[0].dirty, "a.txt rests dirty");
    (state, dir)
}

#[test]
fn a_dirty_resting_tab_is_saved_after_the_delay() {
    let (mut state, dir) = two_tabs("bg-autosave");
    state.set_auto_save(true);
    state.store.clock.freeze();
    state.store.clock.advance(Duration::from_secs(2));
    assert!(!state.poll_background_buffers(), "first look only records");
    state.store.clock.advance(Duration::from_secs(60));
    assert!(state.poll_background_buffers());
    assert_eq!(
        fs::read_to_string(dir.join("workspace").join("a.txt")).unwrap_or_default(),
        "Xalpha\n"
    );
    assert!(!state.editor_tabs()[0].dirty);
}

#[test]
fn a_resting_tab_edited_on_disk_is_never_overwritten_by_auto_save() {
    let (mut state, dir) = two_tabs("bg-conflict");
    state.set_auto_save(true);
    state.store.clock.freeze();
    fs::write(dir.join("workspace").join("a.txt"), "other\n").expect("external");
    state.store.clock.advance(Duration::from_secs(60));
    state.poll_background_buffers();
    state.store.clock.advance(Duration::from_secs(60));
    state.poll_background_buffers();
    assert_eq!(
        fs::read_to_string(dir.join("workspace").join("a.txt")).unwrap_or_default(),
        "other\n"
    );
    assert!(state.editor_tabs()[0].dirty, "the draft stays for the user");
}
