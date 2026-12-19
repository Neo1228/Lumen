//! Pointer-level probes: click a keyed control in the rendered tree and check the state it routes
//! to. One test per control family, so a renamed key or a dropped handler fails here.

use super::bench::viewer_state;
use super::*;
use crate::state::CenterTab;

fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.to_path_buf());
    (dir, state)
}

#[test]
fn history_buttons_walk_between_visited_sessions() {
    let (_dir, mut state) = fresh("history");
    state.new_session();
    // Visit the older session: the newest one goes on the back stack.
    state.select_session(1);
    let newest = 0;
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(is_pressable(&runtime, "nav.history.back"));
    assert!(
        !is_pressable(&runtime, "nav.history.forward"),
        "nothing to go forward to yet"
    );
    assert_eq!(runtime.state().active_index(), 1);
    click(&mut runtime, "nav.history.back");
    let before = runtime.state().active_index();
    assert_eq!(before, newest, "back returns to the session that was left");
    assert!(is_pressable(&runtime, "nav.history.forward"));
    click(&mut runtime, "nav.history.forward");
    assert_eq!(runtime.state().active_index(), 1);
}

#[test]
fn history_buttons_are_inert_with_a_single_session() {
    let (_dir, state) = fresh("history-single");
    let runtime = runtime_for(state, (1512.0, 948.0));
    assert!(!is_pressable(&runtime, "nav.history.back"));
    assert!(!is_pressable(&runtime, "nav.history.forward"));
}

#[test]
fn rail_buttons_switch_the_center_pane() {
    let (_dir, state) = fresh("rail");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "rail.inbox");
    assert_eq!(runtime.state().panels().center_tab, CenterTab::Inbox);
    click(&mut runtime, "rail.tasks");
    assert_eq!(runtime.state().panels().center_tab, CenterTab::Tasks);
    click(&mut runtime, "rail.workspaces");
    assert!(
        !runtime.state().panels().sidebar_open,
        "rail.workspaces folds the sidebar"
    );
    click(&mut runtime, "rail.workspaces");
    assert!(runtime.state().panels().sidebar_open);
    // Settings fills the window, so it is opened last from the overflow menu.
    click(&mut runtime, "rail.more");
    click(&mut runtime, "context.item.3");
    assert_eq!(runtime.state().panels().center_tab, CenterTab::Settings);
}

#[test]
fn sidebar_toggle_and_new_session_buttons_route() {
    let (_dir, state) = fresh("toggle");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "nav.sidebar_toggle");
    assert!(!runtime.state().panels().sidebar_open);
    // With the sidebar folded the toggle moves to the tab strip.
    click(&mut runtime, "sidebar.toggle");
    assert!(runtime.state().panels().sidebar_open);
    let count = runtime.state().sessions().len();
    click(&mut runtime, "tab.new");
    let text = runtime.tree_text().to_owned();
    assert!(
        text.contains("key=newtab.menu"),
        "new-tab popover opens: {text}"
    );
    assert!(text.contains("key=newtab.create.chat"), "{text}");
    assert_eq!(runtime.state().sessions().len(), count, "no session yet");
    click(&mut runtime, "newtab.create.chat");
    assert_eq!(runtime.state().sessions().len(), count + 1);
}

#[test]
fn sidebar_search_field_takes_focus() {
    let (_dir, state) = fresh("search");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(!runtime.state().input().searching);
    click(&mut runtime, "nav.search");
    assert!(runtime.state().input().searching);
    // A second press focuses the field again without wiping a typed query.
    click(&mut runtime, "nav.search");
    assert!(runtime.state().input().searching);
}

#[test]
fn settings_controls_write_their_setting() {
    let (_dir, mut state) = fresh("settings-ctl");
    state.apply_scene("settings");
    state.handle_resize(1512.0, 2600.0);
    let mut runtime = runtime_for(state, (1512.0, 2600.0));
    click(&mut runtime, "settings.nav.appearance");
    click(&mut runtime, "settings.theme.light");
    assert!(!runtime.state().settings().theme_dark);
    click(&mut runtime, "settings.theme.dark");
    assert!(runtime.state().settings().theme_dark);
    click(&mut runtime, "settings.nav.agent");
    click(&mut runtime, "settings.approval.deny");
    assert_eq!(
        runtime.state().settings().approval_mode,
        crate::state::ApprovalMode::Deny
    );
    click(&mut runtime, "settings.approval.ask");
    assert_eq!(
        runtime.state().settings().approval_mode,
        crate::state::ApprovalMode::Ask
    );
    click(&mut runtime, "settings.nav.editor");
    click(&mut runtime, "settings.vim.on");
    assert!(runtime.state().settings().vim_mode);
    click(&mut runtime, "settings.vim.off");
    assert!(!runtime.state().settings().vim_mode);
    click(&mut runtime, "settings.nav.general");
    click(&mut runtime, "settings.awake.always");
    assert_eq!(
        runtime.state().settings().keepawake_mode,
        lumen_integrations::keepawake::KeepAwakeMode::Always
    );
}

#[test]
fn inbox_header_buttons_mark_read_and_clear() {
    let (_dir, mut state) = fresh("inbox-ctl");
    state.apply_scene("inbox-populated");
    assert!(
        state.inbox().iter().any(|entry| !entry.read),
        "scene has unread entries"
    );
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "inbox.readall");
    assert!(runtime.state().inbox().iter().all(|entry| entry.read));
    click(&mut runtime, "inbox.clear");
    assert!(runtime.state().inbox().is_empty());
}

#[test]
fn widen_button_toggles_the_inspector_width() {
    let (dir, mut state) = fresh("widen");
    state.set_open_files_in_side_panel(true);
    let _ = std::fs::write(dir.join("note.rs"), "fn widen() {}\n");
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("note.rs");
    for _ in 0..400 {
        if state.inspector().viewer.is_some() {
            break;
        }
        state.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(state.inspector().viewer.is_some(), "viewer did not open");
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    assert!(!runtime.state().panels().inspector_wide);
    let narrow = runtime.state().layout_widths().inspector;
    click(&mut runtime, "inspector.wide");
    assert!(runtime.state().panels().inspector_wide);
    assert!(
        runtime.state().layout_widths().inspector > narrow,
        "Widen takes the room the chat column can spare"
    );
    click(&mut runtime, "inspector.wide");
    assert!(
        !runtime.state().panels().inspector_wide,
        "the same button restores"
    );
}

#[test]
fn many_sessions_page_through_the_more_row() {
    let (_dir, mut state) = fresh("more");
    for _ in 0..20 {
        state.new_session();
    }
    let mut runtime = runtime_for(state, (900.0, 640.0));
    assert!(is_pressable(&runtime, "sessions.more"));
    assert_eq!(runtime.state().scroll().sidebar_scroll, 0);
    click(&mut runtime, "sessions.more");
    assert!(
        runtime.state().scroll().sidebar_scroll > 0,
        "the row pages the list"
    );
}

#[test]
fn status_bar_files_button_opens_the_inspector() {
    let (_dir, mut state) = fresh("status-files");
    state.toggle_inspector();
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(!runtime.state().panels().inspector_open);
    click(&mut runtime, "status.files");
    assert!(runtime.state().panels().inspector_open);
}

#[test]
fn picker_rows_choose_mode_effort_and_model() {
    use crate::state::PickerKind;
    let (_dir, state) = fresh("pickers-ctl");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    for (opener, prefix, kind) in [
        ("ctrl.mode", "mode.", PickerKind::Modes),
        ("ctrl.effort", "effort.", PickerKind::Models),
        ("ctrl.model", "pick.", PickerKind::Models),
    ] {
        click(&mut runtime, opener);
        assert_eq!(
            runtime.state().picker().kind,
            kind,
            "{opener} opens its picker"
        );
        let row = first_key(&runtime, prefix).unwrap_or_else(|| panic!("no {prefix} row"));
        click(&mut runtime, &row);
        if prefix == "effort." {
            // The slider lives in the model popover: moving it keeps the popover open.
            assert_eq!(
                runtime.state().picker().kind,
                PickerKind::Models,
                "choosing {row} keeps the popover open"
            );
            click(&mut runtime, "picker.scrim");
        }
        assert_eq!(
            runtime.state().picker().kind,
            PickerKind::None,
            "choosing {row} closes the picker"
        );
    }
}

#[test]
fn quick_open_and_jump_rows_pick_their_target() {
    use crate::state::PickerKind;
    let (_dir, mut state) = fresh("quick-ctl");
    state.apply_scene("quick");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert_eq!(runtime.state().picker().kind, PickerKind::Quick);
    if let Some(row) = first_key(&runtime, "quick.") {
        click(&mut runtime, &row);
        assert_eq!(runtime.state().picker().kind, PickerKind::None, "{row}");
    } else {
        // An empty workspace lists no files; the scrim must still close the dialog.
        click(&mut runtime, "picker.scrim");
        assert_eq!(runtime.state().picker().kind, PickerKind::None);
    }
    let (_dir2, mut state) = fresh("jump-ctl");
    state.apply_scene("jump");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert_eq!(runtime.state().picker().kind, PickerKind::Jump);
    let row = first_key(&runtime, "jump.0").expect("the first jump row");
    click(&mut runtime, &row);
    assert_eq!(runtime.state().picker().kind, PickerKind::None, "{row}");
}

#[test]
fn closing_a_session_tab_removes_its_tab() {
    let (_dir, mut state) = fresh("tab-close");
    state.new_session();
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let close = first_key(&runtime, "tab.close.").expect("a close button");
    let before = runtime.tree_text().matches("key=tab.session.").count();
    click(&mut runtime, &close);
    let after = runtime.tree_text().matches("key=tab.session.").count();
    assert!(after < before, "{before} -> {after}");
}

#[test]
fn file_tree_and_viewer_buttons_route() {
    let lines = vec!["first".to_owned(), "second".to_owned(), "third".to_owned()];
    let (_dir, state) = viewer_state("viewer-ctl", "notes.txt", lines, false);
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    assert!(runtime.state().inspector().viewer.is_some());
    // A line press selects that source row.
    click(&mut runtime, "viewline.0");
    assert_eq!(
        runtime
            .state()
            .inspector()
            .viewer
            .and_then(|v| v.selected_line),
        Some(0)
    );
    click(&mut runtime, "viewer.back");
    assert!(
        runtime.state().inspector().viewer.is_none(),
        "back closes the file"
    );
    assert!(is_pressable(&runtime, "files.refresh"));
    click(&mut runtime, "files.refresh");
}

#[test]
fn terminal_pane_controls_are_present_and_pressable() {
    let (_dir, state) = fresh("terminal-ctl");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "rail.more");
    click(&mut runtime, "context.item.0");
    for key in ["terminal.copy", "terminal.restart", "terminal.chat"] {
        assert!(is_pressable(&runtime, key), "{key}");
    }
    // `terminal.chat` leads back to the conversation.
    click(&mut runtime, "terminal.chat");
    assert_eq!(runtime.state().panels().center_tab, CenterTab::Chat);
}

#[test]
fn terminal_toolbar_exposes_split_floating_find_and_more() {
    let (_dir, mut state) = fresh("terminal-toolbar");
    state.apply_scene("terminal-empty");
    let runtime = runtime_for(state, (1512.0, 948.0));
    for key in [
        "terminal.title",
        "terminal.split_right",
        "terminal.split_down",
        "terminal.floating",
        "terminal.find",
        "terminal.more",
        "terminal.quick",
        "terminal.quick_run",
        "terminal.copy",
        "terminal.restart",
        "terminal.chat",
    ] {
        assert!(
            is_pressable(&runtime, key),
            "missing terminal toolbar {key}"
        );
    }
    assert!(
        runtime.tree_text().contains("Rename terminal"),
        "the title opens inline rename: {}",
        runtime.tree_text()
    );
}

#[test]
fn floating_terminal_scene_renders_panel_header_and_resize_edges() {
    let (_dir, mut state) = fresh("floating-panel");
    state.apply_scene("terminal-floating");
    let runtime = runtime_for(state, (1512.0, 948.0));
    for key in [
        "floating.panel",
        "floating.drag",
        "floating.maximize",
        "floating.minimize",
        "floating.close",
        "floating.resize.n",
        "floating.resize.s",
        "floating.resize.e",
        "floating.resize.w",
        "floating.resize.nw",
        "floating.resize.ne",
        "floating.resize.sw",
        "floating.resize.se",
        "floating.terminal.body",
    ] {
        assert!(
            runtime.presented(key).is_some(),
            "floating panel lacks {key}"
        );
    }
    let panel = runtime.presented("floating.panel").expect("panel");
    assert!(panel.w >= 420.0 && panel.h >= 280.0, "{panel:?}");
    assert!(panel.x >= 0.0 && panel.y >= 36.0, "{panel:?}");
}
