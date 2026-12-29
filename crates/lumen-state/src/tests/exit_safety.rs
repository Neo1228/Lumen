use super::support::*;
use crate::*;

#[test]
fn close_asks_about_unsaved_text_and_save_all_writes_it() {
    let (mut state, dir) = editing_state("exit-safety", "old\n");
    let editor = state.code.editor.as_mut().expect("editor");
    editor.text = "new\n".to_owned();
    editor.dirty = true;

    assert!(!state.allow_close(), "dirty text must veto the close");
    assert!(matches!(
        state.confirm_state().map(|confirm| &confirm.kind),
        Some(ConfirmKind::QuitUnsaved)
    ));
    state.quit_saving_all();
    let file = dir.join("workspace/note.rs");
    assert_eq!(std::fs::read_to_string(file).expect("read"), "new\n");
    assert!(state.allow_close());
}

#[test]
fn close_asks_before_stopping_a_running_turn() {
    let (mut state, _dir) = fresh_state("exit-turn");
    assert!(state.allow_close(), "nothing is running yet");

    state.new_session();
    state.simulate_turn(None);
    assert!(!state.allow_close(), "a running turn must veto the close");
    assert!(matches!(
        state.confirm_state().map(|confirm| &confirm.kind),
        Some(ConfirmKind::QuitBusy)
    ));
    state.confirm_cancel();
    state.end_simulated_turn();
    assert!(state.allow_close());
}

#[test]
fn switching_workspace_asks_about_a_dirty_background_tab() {
    let (mut state, dir) = editing_state("switch-safety", "old\n");
    let other_file = dir.join("workspace/other.rs");
    std::fs::write(&other_file, "x\n").expect("write");
    state.open_file("other.rs");
    settle(&mut state);
    state.switch_editor_tab(0);
    let editor = state.code.editor.as_mut().expect("editor");
    editor.text = "new\n".to_owned();
    editor.dirty = true;
    state.switch_editor_tab(1);
    assert!(
        state
            .editor_tabs()
            .iter()
            .any(|tab| tab.dirty && !tab.active)
    );
    let other = dir.join("elsewhere");
    std::fs::create_dir_all(&other).expect("dir");
    let before = state.ws.cwd.clone();

    state.set_workspace(&other);
    assert_eq!(state.ws.cwd, before, "the switch must wait for an answer");
    assert!(matches!(
        state.confirm_state().map(|confirm| &confirm.kind),
        Some(ConfirmKind::SwitchUnsaved { .. })
    ));
    state.switch_saving_all();
    assert_ne!(state.ws.cwd, before);
    let saved = std::fs::read_to_string(dir.join("workspace/note.rs")).expect("read");
    assert_eq!(saved, "new\n");
}

#[test]
fn a_deleted_session_comes_back_in_place() {
    let (mut state, _dir) = fresh_state("delete-undo");
    state.new_session();
    state.new_session();
    let ids =
        |state: &State| -> Vec<String> { state.sessions().iter().map(|s| s.id.clone()).collect() };
    let before = ids(&state);
    state.delete_session_at(1);
    assert_eq!(ids(&state).len(), before.len() - 1);
    assert!(state.undo_session_delete());
    assert_eq!(ids(&state), before);
    assert!(!state.undo_session_delete());
}
