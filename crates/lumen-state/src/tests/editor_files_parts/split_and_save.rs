//! The editable split pane and the off-thread save of large buffers.

use std::fs;

use crate::tests::support::*;

#[test]
fn clicking_the_split_pane_makes_its_buffer_the_editable_one() {
    let (mut state, dir) = fresh_state("split-swap");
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
    state.toggle_split_editor();
    assert!(state.split_show_path("b.txt"));
    assert!(!state.split_editor_on_right());
    state.activate_split_pane();
    assert_eq!(
        state.viewer.as_ref().map(|v| v.path.as_str()),
        Some("b.txt")
    );
    assert_eq!(
        state.split_editor_view().map(|split| split.path.to_owned()),
        Some("a.txt".to_owned()),
        "the other buffer moves to the split pane"
    );
    assert!(state.split_editor_on_right(), "each content keeps its side");
    state.activate_split_pane();
    assert_eq!(
        state.viewer.as_ref().map(|v| v.path.as_str()),
        Some("a.txt")
    );
    assert!(!state.split_editor_on_right());
}

#[test]
fn a_large_buffer_saves_off_the_ui_thread_and_lands_on_disk() {
    let (mut state, dir) = fresh_state("big-save");
    let path = dir.join("workspace").join("big.txt");
    fs::write(&path, "line\n".repeat(60_000)).expect("big");
    state.open_file("big.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    state.handle_key(lumen_input::KeyInput::Text("X".into()));
    state.save_editor(false);
    assert!(
        state.editor_save_in_flight(),
        "a big buffer queues its write"
    );
    wait_for(&mut state, |s| !s.editor_save_in_flight());
    assert!(
        fs::read_to_string(&path)
            .unwrap_or_default()
            .starts_with("Xline")
    );
    assert!(state.editor.as_ref().is_some_and(|e| !e.dirty));
}
