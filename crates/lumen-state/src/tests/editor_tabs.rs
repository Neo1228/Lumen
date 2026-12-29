//! Editor product features: multi-buffer tabs, split editor, multi-cursor, breadcrumbs,
//! Go to Symbol, JSON/CSV table view, image metadata and session restore.

use std::fs;

use super::support::*;
use crate::editor::PendingAction;
use crate::*;

fn open_in(state: &mut State, path: &str, ready: impl Fn(&State) -> bool) {
    state.open_file(path);
    wait_for(state, ready);
}

#[test]
fn tabs_open_switch_reorder_close_reopen_and_recent_list() {
    let (mut state, dir) = fresh_state("tabs-flow");
    let workspace = dir.join("workspace");
    fs::write(workspace.join("a.rs"), "fn a() {}\n").expect("write a");
    fs::write(workspace.join("b.rs"), "fn b() {}\n").expect("write b");

    open_in(&mut state, "a.rs", |s| {
        s.preview.viewer.as_ref().is_some_and(|v| v.path == "a.rs")
    });
    open_in(&mut state, "b.rs", |s| s.editor_tabs().len() == 2);
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter()
            .map(|t| (t.path.as_str(), t.active))
            .collect::<Vec<_>>(),
        vec![("a.rs", false), ("b.rs", true)]
    );
    assert_eq!(
        state.recent_buffers().first().map(String::as_str),
        Some("b.rs")
    );

    // Opening an already open file switches to its tab instead of adding another.
    open_in(&mut state, "a.rs", |s| {
        s.preview.viewer.as_ref().is_some_and(|v| v.path == "a.rs")
    });
    assert_eq!(state.editor_tabs().len(), 2);

    // Editing marks the buffer dirty in its tab, and switching keeps the edits.
    state.enter_edit_mode();
    type_text(&mut state, "// x\n");
    assert!(state.code.editor.as_ref().is_some_and(|e| e.dirty));
    state.switch_editor_tab(1);
    let tabs = state.editor_tabs();
    assert!(tabs[0].dirty && !tabs[1].dirty);
    assert_eq!(
        state.preview.viewer.as_ref().map(|v| v.path.as_str()),
        Some("b.rs")
    );
    state.switch_editor_tab(0);
    assert!(state.code.edit_mode);
    assert_eq!(
        state.code.editor.as_ref().map(|e| e.text.as_str()),
        Some("// x\nfn a() {}\n")
    );

    // Reorder: move the first tab to the end.
    assert!(state.move_editor_tab(0, 1));
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
        vec!["b.rs", "a.rs"]
    );
    assert!(
        tabs.iter()
            .find(|t| t.active)
            .is_some_and(|t| t.path == "a.rs")
    );

    // Drag reorder: pressing a tab and hovering another moves it there.
    state.editor_tab_drag_start(Some("editor.tab.1"), 120.0);
    state.editor_tab_drag_over(Some("editor.tab.0"));
    state.editor_tab_drag_end();
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
        vec!["a.rs", "b.rs"]
    );
    assert!(
        tabs.iter()
            .find(|t| t.active)
            .is_some_and(|t| t.path == "a.rs")
    );
    // Move it back so the rest of the flow closes the active tab at index 1.
    assert!(state.move_editor_tab(0, 1));

    // Closing the active dirty tab asks first.
    state.close_editor_tab(1);
    assert!(matches!(
        state.edit_prompt(),
        Some(EditPrompt::Unsaved(PendingAction::CloseTab(1)))
    ));
    state.resolve_edit_prompt(PromptChoice::Discard);
    wait_for(&mut state, |s| s.editor_tabs().len() == 1);
    assert_eq!(
        state.preview.viewer.as_ref().map(|v| v.path.as_str()),
        Some("b.rs")
    );

    // Reopen brings the closed buffer back.
    assert!(state.reopen_closed_buffer());
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    assert_eq!(
        state.preview.viewer.as_ref().map(|v| v.path.as_str()),
        Some("a.rs")
    );

    // Middle-click closes the tab under the pointer.
    let index = state
        .editor_tabs()
        .iter()
        .find(|tab| tab.path == "b.rs")
        .map(|tab| tab.index)
        .expect("b tab");
    assert!(state.handle_middle_click(Some(&format!("editor.tab.{index}"))));
    wait_for(&mut state, |s| s.editor_tabs().len() == 1);
    assert_eq!(
        state.preview.viewer.as_ref().map(|v| v.path.as_str()),
        Some("a.rs")
    );
    assert!(!state.handle_middle_click(Some("editor.tab.99")));
}

#[test]
fn session_restores_open_buffers_scroll_and_cursor() {
    let (mut state, dir) = fresh_state("restore-buffers");
    let workspace = dir.join("workspace");
    let long: String = (0..220).map(|i| format!("line {i}\n")).collect();
    fs::write(workspace.join("a.rs"), &long).expect("write a");
    fs::write(workspace.join("b.rs"), &long).expect("write b");
    state.handle_resize(1200.0, 640.0);
    open_in(&mut state, "a.rs", |s| s.preview.viewer.is_some());
    open_in(&mut state, "b.rs", |s| s.editor_tabs().len() == 2);
    state.switch_editor_tab(0);
    state.enter_edit_mode();
    state.edit_buffer_for_test(|field| field.move_to(72, false));
    state.preview.viewer_scroll = 160.0;
    state.save();

    let mut restored = State::new_with_data_dir(dir.join("data"));
    wait_for(&mut restored, |s| {
        s.editor_tabs().len() == 2 && s.preview.viewer.is_some()
    });
    let tabs = restored.editor_tabs();
    assert_eq!(
        tabs.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
        vec!["a.rs", "b.rs"]
    );
    let active = tabs.iter().find(|t| t.active).expect("active tab");
    assert_eq!(active.path, "a.rs");
    assert!(restored.code.edit_mode, "editing buffer restored");
    assert_eq!(restored.code.editor.as_ref().map(|e| e.cursor), Some(72));
    assert!(
        (restored.preview.viewer_scroll - 160.0).abs() < 0.01,
        "{}",
        restored.preview.viewer_scroll
    );
}

#[test]
fn preview_tab_is_reused_until_edited_moved_pinned_or_disabled() {
    let (mut state, dir) = fresh_state("preview-tabs");
    let workspace = dir.join("workspace");
    for name in ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"] {
        fs::write(workspace.join(name), format!("fn {name}() {{}}\n")).expect("write file");
    }
    state.open_file_preview("a.rs");
    wait_for(&mut state, |s| {
        s.preview.viewer.as_ref().is_some_and(|v| v.path == "a.rs")
    });
    let tabs = state.editor_tabs();
    assert_eq!(tabs.len(), 1);
    assert!(tabs[0].preview && !tabs[0].pinned, "{tabs:?}");

    // A second single click reuses the same preview tab in place.
    state.open_file_preview("b.rs");
    wait_for(&mut state, |s| {
        s.preview.viewer.as_ref().is_some_and(|v| v.path == "b.rs")
    });
    let tabs = state.editor_tabs();
    assert_eq!(tabs.len(), 1, "preview tab reused: {tabs:?}");
    assert_eq!(tabs[0].path, "b.rs");
    assert!(tabs[0].preview);

    // Editing promotes the preview tab to a permanent tab.
    state.enter_edit_mode();
    type_text(&mut state, "// x\n");
    let tabs = state.editor_tabs();
    assert!(!tabs[0].preview, "edit ends preview: {tabs:?}");
    state.save_editor(false);
    state.exit_edit_mode();

    // The next single click opens a fresh preview tab beside it.
    state.open_file_preview("c.rs");
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter()
            .map(|t| (t.path.as_str(), t.preview))
            .collect::<Vec<_>>(),
        vec![("b.rs", false), ("c.rs", true)]
    );

    // Moving a preview tab makes it permanent.
    assert!(state.move_editor_tab(1, 0));
    assert!(state.editor_tabs().iter().all(|tab| !tab.preview));

    // With Preview tabs off, single-click opens a permanent tab (no reuse, no italic flag).
    state.set_preview_tabs(false);
    state.open_file_preview("d.rs");
    wait_for(&mut state, |s| s.editor_tabs().len() == 3);
    let tabs = state.editor_tabs();
    assert!(tabs.iter().all(|tab| !tab.preview));
    state.set_preview_tabs(true);
    state.open_file_preview("e.rs");
    wait_for(&mut state, |s| s.editor_tabs().len() == 4);
    let tabs = state.editor_tabs();
    assert!(tabs.iter().any(|tab| tab.path == "e.rs" && tab.preview));
}

#[test]
fn pinned_and_preview_state_persist_across_session_restore() {
    let (mut state, dir) = fresh_state("pinned-restore");
    let workspace = dir.join("workspace");
    fs::write(workspace.join("a.rs"), "fn a() {}\n").expect("write a");
    fs::write(workspace.join("b.rs"), "fn b() {}\n").expect("write b");
    open_in(&mut state, "a.rs", |s| s.preview.viewer.is_some());
    state.pin_editor_tab(0);
    state.open_file_preview("b.rs");
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    assert!(state.editor_tabs()[0].pinned);
    assert!(state.editor_tabs()[1].preview);
    state.save();

    let mut restored = State::new_with_data_dir(dir.join("data"));
    wait_for(&mut restored, |s| {
        s.editor_tabs().len() == 2 && s.preview.viewer.is_some()
    });
    let tabs = restored.editor_tabs();
    assert_eq!(tabs[0].path, "a.rs");
    assert!(tabs[0].pinned, "{tabs:?}");
    let b = tabs
        .iter()
        .find(|tab| tab.path == "b.rs")
        .expect("b restored");
    assert!(b.preview, "preview flag restored: {tabs:?}");
}
