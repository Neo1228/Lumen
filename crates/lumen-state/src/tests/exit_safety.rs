use super::support::*;
use crate::*;

#[test]
fn close_asks_about_unsaved_text_and_save_all_writes_it() {
    let (mut state, dir) = editing_state("exit-safety", "old\n");
    let editor = state.editor.as_mut().expect("editor");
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
