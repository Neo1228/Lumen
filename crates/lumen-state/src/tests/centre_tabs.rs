//! Files, diffs and the browser as tabs of the centre pane: one strip per workspace, preview
//! tabs, pinning, closing, persistence, keyboard navigation, and the side-panel option.

use std::fs;

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::tabs::TabKind;

use super::support::*;
use crate::*;

fn editor(path: &str) -> TabKind {
    TabKind::Editor(path.to_owned())
}

fn strip_editors(state: &State) -> Vec<String> {
    state
        .tabs()
        .tabs
        .iter()
        .filter_map(|tab| tab.editor_path().map(str::to_owned))
        .collect()
}

fn open_in(state: &mut State, path: &str) {
    state.open_file(path);
    let want = path.to_owned();
    wait_for(state, move |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == want)
    });
}

fn workspace_with(tag: &str, files: &[&str]) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let workspace = dir.join("workspace");
    for name in files {
        fs::write(workspace.join(name), format!("fn {}() {{}}\n", name.len())).expect("write");
    }
    state.handle_resize(1400.0, 800.0);
    (state, dir)
}

#[test]
fn a_single_click_file_replaces_the_preview_tab_in_place() {
    let (mut state, _dir) = workspace_with("centre-preview", &["a.rs", "b.rs", "c.rs"]);
    open_in(&mut state, "a.rs");
    state.open_file_preview("b.rs");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "b.rs")
    });
    assert!(
        state
            .editor_tab_info("b.rs")
            .is_some_and(|info| info.preview)
    );
    state.open_file_preview("c.rs");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "c.rs")
    });
    assert_eq!(
        strip_editors(&state),
        vec!["a.rs", "c.rs"],
        "b was a preview and gave way"
    );
    assert_eq!(state.tabs().active, editor("c.rs"));
    // A double click makes it permanent: the next preview opens beside it.
    state.make_editor_tab_permanent(state.editor_tab_for_path("c.rs").expect("slot"));
    state.open_file_preview("b.rs");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "b.rs")
    });
    assert_eq!(strip_editors(&state), vec!["a.rs", "c.rs", "b.rs"]);
}

#[test]
fn closing_a_centre_tab_closes_its_buffer_and_falls_back_to_a_neighbour() {
    let (mut state, _dir) = workspace_with("centre-close", &["a.rs", "b.rs"]);
    open_in(&mut state, "a.rs");
    open_in(&mut state, "b.rs");
    state.close_tab(&tabs::tab_id_from_kind(&editor("b.rs")));
    assert_eq!(strip_editors(&state), vec!["a.rs"]);
    assert_eq!(state.editor_tabs().len(), 1);
    assert_eq!(state.tabs().active, editor("a.rs"));
    assert_eq!(state.viewer.as_ref().map(|v| v.path.as_str()), Some("a.rs"));
    state.close_tab(&tabs::tab_id_from_kind(&editor("a.rs")));
    assert!(strip_editors(&state).is_empty());
    assert!(state.viewer.is_none());
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.check_invariants().expect("workbench stays valid");
}

#[test]
fn a_dirty_centre_tab_asks_before_it_closes() {
    let (mut state, _dir) = workspace_with("centre-dirty", &["a.rs"]);
    open_in(&mut state, "a.rs");
    state.enter_edit_mode();
    state.handle_key(lumen_input::KeyInput::Text("x".into()));
    assert!(state.editor_tab_info("a.rs").is_some_and(|info| info.dirty));
    state.close_tab(&tabs::tab_id_from_kind(&editor("a.rs")));
    assert!(state.edit_prompt().is_some(), "Save, Discard or Cancel");
    assert_eq!(
        strip_editors(&state),
        vec!["a.rs"],
        "still open until answered"
    );
}

#[test]
fn a_file_splits_beside_the_chat_but_not_off_a_pane_of_its_own() {
    let (mut state, _dir) = workspace_with("centre-split", &["a.rs"]);
    open_in(&mut state, "a.rs");
    state.move_tab_to_group(&editor("a.rs"), 1);
    assert_eq!(
        state.bench.group_of(&editor("a.rs")),
        Some(PRIMARY_GROUP),
        "there is no pane 1 to move to"
    );
    state.split_tab_by_key("tab.editor.a.rs", lumen_core::dock::SplitAxis::Horizontal);
    let pane = state.bench.group_of(&editor("a.rs")).expect("open");
    assert_ne!(pane, PRIMARY_GROUP);
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.split_tab_by_key(
        &format!("dock.{pane}.tab.editor.a.rs"),
        lumen_core::dock::SplitAxis::Vertical,
    );
    assert_eq!(state.dock().leaf_groups().len(), 2);
    state.check_invariants().expect("workbench stays valid");
}

#[test]
fn centre_tabs_survive_a_restart_with_the_active_one_in_front() {
    let (mut state, dir) = workspace_with("centre-restore", &["a.rs", "b.rs"]);
    open_in(&mut state, "a.rs");
    open_in(&mut state, "b.rs");
    state.select_tab_kind(editor("a.rs"));
    state.save();

    let mut restored = State::new_with_data_dir(dir.join("data"));
    wait_for(&mut restored, |s| {
        s.editor_tabs().len() == 2 && s.viewer.is_some()
    });
    restored.tick();
    assert_eq!(strip_editors(&restored), vec!["a.rs", "b.rs"]);
    assert_eq!(restored.tabs().active, editor("a.rs"));
    assert_eq!(restored.center_tab(), CenterTab::Editor);
    assert_eq!(
        restored.viewer.as_ref().map(|v| v.path.as_str()),
        Some("a.rs")
    );
    restored.check_invariants().expect("workbench stays valid");
}
