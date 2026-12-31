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
        s.preview.viewer.as_ref().is_some_and(|v| v.path == "a.txt")
    });
    state.open_file("b.txt");
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    state.switch_editor_tab(0);
    state.toggle_split_editor();
    assert!(state.split_show_path("b.txt"));
    assert!(!state.split_editor_on_right());
    state.activate_split_pane();
    assert_eq!(
        state.preview.viewer.as_ref().map(|v| v.path.as_str()),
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
        state.preview.viewer.as_ref().map(|v| v.path.as_str()),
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
    wait_for(&mut state, |s| s.preview.viewer.is_some());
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
    assert!(state.code.editor.as_ref().is_some_and(|e| !e.dirty));
}

fn two_files(tag: &str) -> (crate::State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let workspace = dir.join("workspace");
    fs::write(workspace.join("a.txt"), "alpha\nbravo\n").expect("a");
    fs::write(workspace.join("b.txt"), "beta\n").expect("b");
    state.open_file("a.txt");
    wait_for(&mut state, |s| {
        s.preview.viewer.as_ref().is_some_and(|v| v.path == "a.txt")
    });
    state.open_file("b.txt");
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    state.switch_editor_tab(0);
    (state, dir)
}

#[test]
fn typing_after_a_pane_swap_edits_the_pane_that_was_clicked() {
    let (mut state, _dir) = two_files("split-type");
    state.toggle_split_editor();
    assert!(state.split_show_path("b.txt"));
    state.activate_split_pane();
    state.enter_edit_mode();
    state.handle_key(lumen_input::KeyInput::Text("X".into()));
    assert_eq!(
        state.code.editor.as_ref().map(|e| e.path.as_str()),
        Some("b.txt")
    );
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|e| e.text.starts_with('X'))
    );
    let other = state
        .editor_tabs()
        .into_iter()
        .find(|tab| tab.path == "a.txt");
    assert!(
        other.is_some_and(|tab| !tab.dirty),
        "the other file is untouched"
    );
}

#[test]
fn a_click_in_the_split_pane_of_the_same_file_places_the_shared_caret() {
    let (mut state, _dir) = two_files("split-caret");
    state.enter_edit_mode();
    state.toggle_split_editor();
    state.frame.pointer = (10_000.0, 0.0);
    state.split_line_press(1);
    let editor = state.code.editor.as_ref().expect("editor");
    assert_eq!(
        editor.cursor,
        "alpha\nbravo".len(),
        "caret at the end of line 2"
    );
    assert_eq!(
        state.split_editor_view().and_then(|split| split.caret),
        Some((1, 5))
    );
    state.handle_key(lumen_input::KeyInput::Text("!".into()));
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|e| e.text == "alpha\nbravo!\n")
    );
}

#[test]
fn a_dragged_row_opens_the_folder_it_rests_on_after_half_a_second() {
    let (mut state, dir) = fresh_state("drag-expand");
    let workspace = dir.join("workspace");
    fs::create_dir_all(workspace.join("sub")).expect("sub");
    fs::write(workspace.join("sub").join("inner.txt"), "x").expect("inner");
    fs::write(workspace.join("moving.txt"), "y").expect("moving");
    state.reload_files();
    wait_for(&mut state, |s| {
        s.file_rows().iter().any(|entry| entry.path == "sub")
    });
    state.store.clock.freeze();
    state.file_row_pointer_down("moving.txt", false, false, false, (0.0, 0.0));
    state.frame.hovered = Some("dir.sub".to_owned());
    assert!(
        state.file_pointer_move(60.0, 60.0),
        "the press became a drag"
    );
    assert!(
        !state.poll_file_drag(),
        "the first look only starts the timer"
    );
    state
        .store
        .clock
        .advance(std::time::Duration::from_millis(300));
    assert!(!state.poll_file_drag());
    assert!(!state.expanded_dirs_contains("sub"));
    state
        .store
        .clock
        .advance(std::time::Duration::from_millis(300));
    assert!(state.poll_file_drag());
    assert!(state.expanded_dirs_contains("sub"));
}

#[test]
fn the_split_comes_back_after_a_restart() {
    let (mut state, dir) = two_files("split-restore");
    state.toggle_split_editor();
    assert!(state.split_show_path("b.txt"));
    state.toggle_split_scroll_sync();
    state.focus_primary_pane();
    state.save_now();
    state.flush_saves();
    drop(state);
    let mut reopened = crate::State::new_with_data_dir(dir.join("data"));
    wait_for(&mut reopened, |s| s.split_editor_view().is_some());
    let split = reopened.split_editor_view().expect("split");
    assert_eq!(split.path, "b.txt");
    assert!(!split.editor_right);
    assert!(reopened.split_scroll_sync());
    assert_eq!(
        reopened.preview.viewer.as_ref().map(|v| v.path.as_str()),
        Some("a.txt")
    );
}
