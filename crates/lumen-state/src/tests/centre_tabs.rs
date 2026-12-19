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
fn opening_a_file_adds_a_centre_tab_and_leaves_the_inspector_alone() {
    let (mut state, _dir) = workspace_with("centre-open", &["a.rs", "b.rs"]);
    assert!(state.editor_in_centre(), "centre tabs are the default");
    state.inspector_open = false;
    open_in(&mut state, "a.rs");
    assert_eq!(state.center_tab(), CenterTab::Editor);
    assert_eq!(state.tabs().active, editor("a.rs"));
    assert_eq!(state.focus(), FocusArea::Viewer);
    assert!(
        !state.inspector_open,
        "opening a file keeps the side panel as it was"
    );
    assert!(!state.viewer_in_inspector());
    open_in(&mut state, "b.rs");
    assert_eq!(strip_editors(&state), vec!["a.rs", "b.rs"]);
    assert_eq!(state.tabs().active, editor("b.rs"));
    state.check_invariants().expect("workbench stays valid");
}

#[test]
fn editor_tabs_sit_beside_chat_tabs_and_selecting_them_switches_the_buffer() {
    let (mut state, _dir) = workspace_with("centre-select", &["a.rs", "b.rs"]);
    open_in(&mut state, "a.rs");
    open_in(&mut state, "b.rs");
    let chat = state
        .tabs()
        .tabs
        .iter()
        .find(|tab| matches!(tab, TabKind::Session(_)))
        .cloned()
        .expect("a chat tab");
    state.select_tab_kind(chat);
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert_ne!(
        state.focus(),
        FocusArea::Viewer,
        "typing goes to the chat again"
    );
    state.select_tab_kind(editor("a.rs"));
    assert_eq!(state.center_tab(), CenterTab::Editor);
    assert_eq!(state.viewer.as_ref().map(|v| v.path.as_str()), Some("a.rs"));
    assert_eq!(state.focus(), FocusArea::Viewer);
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
fn pinning_a_centre_tab_pins_the_buffer_and_moves_it_to_the_front() {
    let (mut state, _dir) = workspace_with("centre-pin", &["a.rs", "b.rs"]);
    open_in(&mut state, "a.rs");
    open_in(&mut state, "b.rs");
    state.toggle_pin_tab(PRIMARY_GROUP, &editor("b.rs"));
    assert!(state.tabs().is_pinned(&editor("b.rs")));
    assert!(
        state
            .editor_tab_info("b.rs")
            .is_some_and(|info| info.pinned)
    );
    assert_eq!(
        state.tabs().tabs.first(),
        Some(&editor("b.rs")),
        "pinned tabs lead the strip"
    );
    state.toggle_pin_tab(PRIMARY_GROUP, &editor("b.rs"));
    assert!(!state.tabs().is_pinned(&editor("b.rs")));
    assert!(
        state
            .editor_tab_info("b.rs")
            .is_some_and(|info| !info.pinned)
    );
}

#[test]
fn centre_tabs_cycle_and_reorder_with_the_rest_of_the_strip() {
    let (mut state, _dir) = workspace_with("centre-cycle", &["a.rs", "b.rs"]);
    open_in(&mut state, "a.rs");
    open_in(&mut state, "b.rs");
    state.settings_ui.prefs.tab_order = TabOrder::Position;
    state.select_tab_kind(editor("a.rs"));
    state.cycle_tab(1);
    assert_eq!(state.tabs().active, editor("b.rs"));
    state.cycle_tab(-1);
    assert_eq!(state.tabs().active, editor("a.rs"));
    // Tab number shortcuts pick the nth tab of the strip, files included.
    let nth = state
        .tabs()
        .tabs
        .iter()
        .position(|tab| *tab == editor("b.rs"))
        .expect("b");
    let digit = char::from_digit((nth + 1) as u32, 10).expect("digit");
    assert!(state.handle_chord(lumen_input::Chord {
        key: lumen_input::ChordKey::Char(digit),
        mods: lumen_input::ChordMods {
            shift: false,
            alt: false,
            cmd: true
        },
    }));
    assert_eq!(state.tabs().active, editor("b.rs"));
    // Moving a tab left changes the strip order.
    let before = state
        .tabs()
        .tabs
        .iter()
        .position(|tab| *tab == editor("b.rs"))
        .expect("b");
    state.move_tab(PRIMARY_GROUP, &editor("b.rs"), -1);
    let after = state
        .tabs()
        .tabs
        .iter()
        .position(|tab| *tab == editor("b.rs"))
        .expect("b");
    assert_eq!(after + 1, before);
}

#[test]
fn files_never_move_into_a_split_pane() {
    let (mut state, _dir) = workspace_with("centre-nosplit", &["a.rs"]);
    open_in(&mut state, "a.rs");
    state.move_tab_to_group(&editor("a.rs"), 1);
    assert_eq!(state.bench.group_of(&editor("a.rs")), Some(PRIMARY_GROUP));
    assert!(
        state
            .bench
            .split(
                editor("a.rs"),
                PRIMARY_GROUP,
                lumen_core::dock::DockEdge::Right
            )
            .is_none()
    );
}

#[test]
fn escape_in_the_centre_does_not_close_every_buffer() {
    let (mut state, _dir) = workspace_with("centre-escape", &["a.rs", "b.rs"]);
    open_in(&mut state, "a.rs");
    open_in(&mut state, "b.rs");
    state.handle_key(lumen_input::KeyInput::Escape);
    assert_eq!(state.editor_tabs().len(), 2);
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

#[test]
fn the_side_panel_option_keeps_files_out_of_the_strip() {
    let (mut state, _dir) = workspace_with("centre-side", &["a.rs", "b.rs"]);
    open_in(&mut state, "a.rs");
    assert_eq!(strip_editors(&state), vec!["a.rs"]);
    state.set_open_files_in_side_panel(true);
    assert!(
        strip_editors(&state).is_empty(),
        "turning it on takes the tabs out"
    );
    assert!(state.viewer_in_inspector());
    assert!(state.inspector_open);
    open_in(&mut state, "b.rs");
    assert!(strip_editors(&state).is_empty());
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert_eq!(state.focus(), FocusArea::Viewer);
    state.set_open_files_in_side_panel(false);
    assert_eq!(
        strip_editors(&state).len(),
        2,
        "turning it off brings them back"
    );
    state.check_invariants().expect("workbench stays valid");
}

#[test]
fn the_viewer_pane_is_the_centre_pane_not_the_inspector() {
    let (mut state, _dir) = workspace_with("centre-geometry", &["a.rs"]);
    open_in(&mut state, "a.rs");
    let widths = state.layout_widths();
    let (left, width) = state.viewer_pane();
    assert!(
        (left - (widths.rail + widths.sidebar)).abs() < 1.0,
        "left {left}"
    );
    assert!(
        width > widths.inspector,
        "the centre pane is wider than the inspector"
    );
    state.set_open_files_in_side_panel(true);
    let (left, width) = state.viewer_pane();
    assert!((left - (state.viewport.0 - widths.inspector)).abs() < 1.0);
    assert!((width - widths.inspector).abs() < 1.0);
}

#[test]
fn the_diff_opens_as_a_tab_and_closes_with_its_tab() {
    let (mut state, _dir) = workspace_with("centre-diff", &["a.rs"]);
    state.open_diff_for("a.rs", None, DiffSource::Unstaged, None);
    assert_eq!(state.center_tab(), CenterTab::Diff);
    assert!(state.tabs().tabs.contains(&TabKind::Diff));
    assert!(state.centre_diff_visible());
    state.close_tab(&tabs::tab_id_from_kind(&TabKind::Diff));
    assert!(state.diff().is_none());
    assert!(!state.tabs().tabs.contains(&TabKind::Diff));
    assert_ne!(state.center_tab(), CenterTab::Diff);
}

#[test]
fn the_browser_is_a_tab_that_hides_when_another_tab_comes_forward() {
    let (mut state, _dir) = workspace_with("centre-browser", &[]);
    state.browser_show_panel();
    assert_eq!(state.center_tab(), CenterTab::Browser);
    assert!(state.browser().open);
    let chat = state
        .tabs()
        .tabs
        .iter()
        .find(|tab| matches!(tab, TabKind::Session(_)))
        .cloned()
        .expect("a chat tab");
    state.select_tab_kind(chat);
    assert!(!state.browser().open, "the page stops streaming off screen");
    assert!(
        state.tabs().tabs.contains(&TabKind::Browser),
        "the tab stays"
    );
    state.select_tab_kind(TabKind::Browser);
    assert!(state.browser().open);
    state.close_tab(&tabs::tab_id_from_kind(&TabKind::Browser));
    assert!(!state.browser().open);
    assert!(!state.tabs().tabs.contains(&TabKind::Browser));
}
