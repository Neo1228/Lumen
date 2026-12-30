//! Keymap rows for the surfaces the reference app binds: scoped chords that share a key, the
//! sidebar and workspace actions, editor navigation, explorer operations and bot items.

use super::support::*;
use crate::*;
use lumen_input::chord::parse;
use lumen_keymap::table::Scope;

fn press(state: &mut State, action: &str) -> bool {
    let chord = state.app.keys.map.chords(action)[0];
    state.handle_chord(chord)
}

#[test]
fn scoped_rows_share_a_chord_and_resolve_by_surface() {
    let (state, _dir) = fresh_state("keymap-scoped");
    let shared = parse("Mod+Alt+C").expect("chord");
    let in_explorer = state
        .app
        .keys
        .map
        .resolve_where(shared, |scope| scope == Scope::Explorer)
        .expect("explorer row");
    let in_editor = state
        .app
        .keys
        .map
        .resolve_where(shared, |scope| scope == Scope::Editor)
        .expect("editor row");
    assert_eq!(in_explorer.def.id, "fileExplorer.copyPath");
    assert_eq!(in_editor.def.id, "editor.copyContext");
    assert!(state.app.keys.map.diagnostics().is_empty());
}

#[test]
fn explorer_rows_fire_only_while_the_explorer_has_focus() {
    let (mut state, _dir) = fresh_state("keymap-explorer-scope");
    state.show_files();
    let before = state.file_show_dotfiles();
    assert!(press(&mut state, "fileExplorer.toggleDotfiles"));
    assert_ne!(state.file_show_dotfiles(), before);
    state.set_focus(FocusArea::Chat);
    let now = state.file_show_dotfiles();
    let chord = state.app.keys.map.chords("fileExplorer.toggleDotfiles")[0];
    state.handle_chord(chord);
    assert_eq!(
        state.file_show_dotfiles(),
        now,
        "the chord belongs to the explorer"
    );
}

#[test]
fn every_new_surface_row_has_a_handler() {
    let (mut state, _dir) = fresh_state("keymap-handlers");
    for id in [
        "tab.newMarkdown",
        "sourceControl.sendReviewNotes",
        "app.forceReload",
        "editor.copyContext",
        "terminal.focusNextPane",
        "fileExplorer.undo",
    ] {
        assert!(state.run_surface_action(id), "{id}");
    }
    assert!(!state.run_surface_action("not.an.action"));
}
