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
        s.preview.viewer.as_ref().is_some_and(|v| v.path == "a.txt")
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

#[test]
fn reloading_over_a_dirty_buffer_keeps_the_discarded_edits_one_undo_away() {
    use crate::editor::{EditPrompt, PromptChoice};
    let (mut state, dir) = editing_state("reload-undo", "one\n");
    state.handle_key(lumen_input::KeyInput::Text("X".into()));
    fs::write(dir.join("workspace/note.rs"), "from outside\n").expect("external");
    state.store.clock.freeze();
    state.store.clock.advance(Duration::from_secs(2));
    assert!(state.poll_editor_disk());
    assert_eq!(state.edit_prompt(), Some(&EditPrompt::Conflict));
    state.resolve_edit_prompt(PromptChoice::Reload);
    let text = |s: &crate::State| s.code.editor.as_ref().map(|e| e.text.clone());
    assert_eq!(text(&state).as_deref(), Some("from outside\n"));
    assert!(state.code.editor.as_ref().is_some_and(|e| !e.dirty));
    state.handle_key(lumen_input::KeyInput::Undo);
    assert_eq!(text(&state).as_deref(), Some("Xone\n"), "the draft returns");
}

#[test]
fn a_kept_conflict_does_not_raise_the_banner_again() {
    use crate::editor::PromptChoice;
    let (mut state, dir) = editing_state("keep-conflict", "one\n");
    state.handle_key(lumen_input::KeyInput::Text("X".into()));
    fs::write(dir.join("workspace/note.rs"), "from outside\n").expect("external");
    state.store.clock.freeze();
    state.store.clock.advance(Duration::from_secs(2));
    assert!(state.poll_editor_disk());
    state.resolve_edit_prompt(PromptChoice::Cancel);
    state.store.clock.advance(Duration::from_secs(2));
    assert!(!state.poll_editor_disk());
    assert!(state.edit_prompt().is_none());
}
