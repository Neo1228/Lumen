//! State tests: scrolling, context menus, pointer and focus.

use std::fs;

use super::support::*;
use crate::status::StatusMessage;
use crate::types::*;
use crate::*;
use lumen_core::dock::{DockDropZone, DockEdge, PRIMARY_GROUP, SplitAxis};
use lumen_core::tabs::{TabKind, TabModel};
use lumen_input::KeyInput;

#[test]
fn focus_change_updates_or_clears_focused_seam() {
    let dir = fresh_dir("focus-seam");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.on_focus_key(Some("resize.right"));
    assert!(state.focused_seam.is_some());
    state.on_focus_key(Some("tab.session.other"));
    assert!(state.focused_seam.is_none());
    state.on_focus_key(Some("resize.split.col.3"));
    assert!(state.focused_seam.is_some());
    state.on_focus_key(None);
    assert!(state.focused_seam.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn context_menu_key_closes_menu_without_editing_draft() {
    let dir = fresh_dir("ctx-consume");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.draft = "keep".into();
    state.cursor = 4;
    state.handle_context(100.0, 100.0, Some("session.0".into()));
    state.handle_key(KeyInput::Backspace);
    assert!(state.context_menu.is_none());
    assert_eq!(state.draft, "keep");
    state.handle_context(100.0, 100.0, Some("session.0".into()));
    state.handle_key(KeyInput::Text("x".into()));
    assert!(
        state.context_menu.is_some(),
        "a letter is typeahead, not a dismissal"
    );
    assert_eq!(state.draft, "keep");
    state.handle_context(100.0, 100.0, Some("session.0".into()));
    state.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 1,
        lines: vec!["x".into()],
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        search: String::new(),
        search_matches: Vec::new(),
        search_index: 0,
        selected_line: None,
    });
    state.handle_key(KeyInput::Escape);
    assert!(state.context_menu.is_none());
    assert!(state.viewer.is_some(), "Escape should only close the menu");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn split_group_shortcuts_close_and_follow_focused_group() {
    let dir = fresh_dir("split-shortcuts");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    let ids: Vec<String> = state
        .sessions
        .iter()
        .take(2)
        .map(|session| session.id.clone())
        .collect();
    let mut tabs = TabModel::new(ids[0].clone());
    tabs.open_session(&ids[1]);
    state.replace_tabs(tabs);
    state.active = 0;
    state.select_session(0);
    state.open_tab_in_split_at(
        TabKind::Session(ids[1].clone()),
        PRIMARY_GROUP,
        DockEdge::Right,
    );
    let group = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP)
        .expect("split group");
    assert_eq!(state.focused_group(), group);
    assert!(
        state
            .dock()
            .group(group)
            .is_some_and(|m| m.tabs.contains(&TabKind::Session(ids[1].clone())))
    );
    state.handle_key(KeyInput::CloseTab);
    assert!(state.dock().group(group).is_none());
    assert_eq!(state.focused_group(), PRIMARY_GROUP);
    assert!(
        state
            .tabs()
            .tabs
            .contains(&TabKind::Session(ids[0].clone()))
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn split_group_tab_reorder_and_wheel_routing_work() {
    let dir = fresh_dir("split-reorder-scroll");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    let ids: Vec<String> = state
        .sessions
        .iter()
        .take(2)
        .map(|session| session.id.clone())
        .collect();
    let mut tabs = TabModel::new(ids[0].clone());
    tabs.open_session(&ids[1]);
    state.replace_tabs(tabs);
    state.active = 0;
    state.select_session(0);
    state.open_tab_in_split(TabKind::Settings, SplitAxis::Horizontal);
    let group = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP)
        .expect("split group");
    // Add a second tab to the split group so reorder is observable.
    assert!(
        state
            .bench
            .move_to(&TabKind::Session(ids[1].clone()), group)
    );
    assert!(state.bench.select(group, &TabKind::Settings));
    let rect = state.dock_geometry_abs().group(group).expect("group rect");
    state.handle_pointer_down(
        rect.x + rect.w * 0.5,
        rect.y + 12.0,
        Some(format!("dock.{group}.tab.settings")),
    );
    let target_key = format!("dock.{group}.tab.session.{}", ids[1]);
    state.set_hover(Some(target_key.clone()));
    state.handle_pointer_move(rect.x + rect.w * 0.5 - 24.0, rect.y + 12.0);
    assert_eq!(state.dock_drop(), Some(DockDropZone::Center(group)));
    state.handle_pointer_up(
        rect.x + rect.w * 0.5 - 24.0,
        rect.y + 12.0,
        Some(target_key),
    );
    let model = state.dock().group(group).expect("group");
    assert_eq!(model.tabs.len(), 2);
    assert_eq!(model.tabs[0], TabKind::Session(ids[1].clone()));
    assert_eq!(model.tabs[1], TabKind::Settings);

    state.show_center(CenterTab::Chat);
    state.handle_scroll_at(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, -120.0);
    assert!(state.settings_scroll > 0.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scroll_offsets_are_clamped_to_content() {
    let dir = fresh_dir("scroll-clamp");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.show_center(CenterTab::Settings);
    state.handle_scroll_at(1000.0, 400.0, -10_000.0);
    assert!(state.settings_scroll <= state.max_settings_scroll());
    state.show_center(CenterTab::Inbox);
    state.push_inbox("a", "b", "turn", "s");
    state.push_inbox("c", "d", "turn", "s");
    state.handle_scroll_at(1000.0, 400.0, -10_000.0);
    assert!(state.inbox_scroll <= state.inbox.len());
    state.show_center(CenterTab::Chat);
    let widths = state.layout_widths();
    state.handle_scroll_at(widths.rail + 20.0, 400.0, -10_000.0);
    assert!(state.sidebar_scroll <= state.filtered_sessions().len());
    state.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 10,
        lines: vec!["a".into(), "b".into()],
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        search: String::new(),
        search_matches: Vec::new(),
        search_index: 0,
        selected_line: None,
    });
    state.set_focus(FocusArea::Viewer);
    state.handle_scroll(-10_000.0);
    assert!(state.viewer_scroll >= 0.0);
    assert!(state.viewer_scroll <= state.max_viewer_scroll());
    for _ in 0..20 {
        state.handle_scroll_at(1000.0, 400.0, -10_000.0);
    }
    assert!(state.scroll_up.is_finite());
    assert!(state.scroll_up <= state.max_chat_scroll());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn focused_group_resets_and_seam_keyboard_resize_work() {
    let dir = fresh_dir("group-seam");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    let ids: Vec<String> = state
        .sessions
        .iter()
        .take(2)
        .map(|session| session.id.clone())
        .collect();
    let mut tabs = TabModel::new(ids[0].clone());
    tabs.open_session(&ids[1]);
    state.replace_tabs(tabs);
    state.active = 0;
    state.select_session(0);
    state.open_tab_in_split(TabKind::Settings, SplitAxis::Horizontal);
    let group = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP)
        .expect("split group");
    assert_eq!(state.focused_group(), group);
    state.focus_composer();
    assert_eq!(state.focused_group(), PRIMARY_GROUP);
    let primary_rect = state
        .dock_geometry_abs()
        .group(PRIMARY_GROUP)
        .expect("primary rect");
    state.set_focused_group(group);
    state.handle_pointer_down(
        primary_rect.x + primary_rect.w * 0.5,
        primary_rect.y + primary_rect.h * 0.5,
        None,
    );
    assert_eq!(state.focused_group(), PRIMARY_GROUP);

    // Sidebar seam keyboard resize.
    let widths = state.layout_widths();
    let seam_x = widths.rail + widths.sidebar;
    state.handle_pointer_down(seam_x, 120.0, None);
    assert_eq!(state.focused_seam, Some(FocusedSeam::Sidebar));
    let before = state.sidebar_width;
    state.handle_key(KeyInput::Right);
    assert!(state.sidebar_width > before);
    state.handle_key(KeyInput::Left);
    assert!((state.sidebar_width - before).abs() < 0.01);
    state.handle_key(KeyInput::End);
    assert_eq!(state.sidebar_width, lumen_core::layout::LEFT_SIDEBAR_MAX);
    state.handle_key(KeyInput::Home);
    assert_eq!(state.sidebar_width, lumen_core::layout::LEFT_SIDEBAR_MIN);

    // Split seam keyboard resize.
    let seam = state
        .dock_geometry_abs()
        .seams
        .first()
        .copied()
        .expect("split seam");
    state.handle_pointer_down(
        seam.rect.x + seam.rect.w * 0.5,
        seam.rect.y + 40.0,
        Some(format!("resize.split.col.{}", seam.id)),
    );
    assert_eq!(state.focused_seam, Some(FocusedSeam::Split(seam.id)));
    let ratio = state.dock().split_ratio(seam.id).unwrap_or(0.5);
    state.handle_key(KeyInput::Right);
    assert!(state.dock().split_ratio(seam.id).unwrap_or(0.0) > ratio);
    state.handle_key(KeyInput::Left);
    assert!((state.dock().split_ratio(seam.id).unwrap_or(0.0) - ratio).abs() < 0.001);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn context_menu_arrows_are_swallowed_and_scroll_clamps_use_visible_max() {
    let dir = fresh_dir("ctx-arrow-scroll");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_resize(1568.0, 640.0);
    state.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 10,
        lines: vec!["one".into(), "two".into()],
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        search: String::new(),
        search_matches: Vec::new(),
        search_index: 0,
        selected_line: None,
    });
    state.set_focus(FocusArea::Viewer);
    state.handle_context(10.0, 10.0, Some("tab.settings".into()));
    state.handle_key(KeyInput::Down);
    assert!(
        state.context_menu.is_some(),
        "arrows move the menu highlight"
    );
    assert_eq!(
        state.viewer_scroll, 0.0,
        "and never scroll the viewer behind it"
    );
    state.handle_key(KeyInput::Escape);
    assert!(state.context_menu.is_none());
    state.viewer = None;

    // Files clamp uses visible rows, not raw row count.
    state.tree.dir_children.insert(
        String::new(),
        (0..60)
            .map(|index| (format!("f{index}.txt"), false))
            .collect(),
    );
    // Direct mutation of `dir_children` must invalidate the cached flattened rows.
    state.bump_file_tree();
    let widths = state.layout_widths();
    state.handle_scroll_at(state.viewport.0 - widths.inspector + 8.0, 400.0, -100_000.0);
    assert_eq!(state.files_scroll, state.max_files_scroll());
    let rows = state.file_rows().len();
    assert!(state.files_scroll < rows);

    // Sidebar clamp uses visible session slots.
    let clone = state.sessions[0].clone();
    for index in 0..24 {
        let mut extra = clone.clone();
        extra.id = format!("extra-{index}");
        extra.title = format!("Extra {index}");
        state.sessions.push(extra);
    }
    state.handle_scroll_at(widths.rail + 40.0, 400.0, -100_000.0);
    assert_eq!(state.sidebar_scroll, state.max_sidebar_scroll());
    assert!(state.sidebar_scroll < state.sessions.len());

    // Inbox clamp uses scrollable page height in 28px steps.
    state.show_center(CenterTab::Inbox);
    for index in 0..40 {
        state.push_inbox("t", &format!("b{index}"), "turn", "s");
    }
    state.handle_scroll_at(1000.0, 400.0, -100_000.0);
    assert_eq!(state.inbox_scroll, state.max_inbox_scroll());
    assert!(state.inbox_scroll > 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn anchored_chat_scroll_preserves_reader_offset() {
    let dir = fresh_dir("anchor");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.scroll_up = 60.0;
    let first = state.anchored_chat_scroll("session-a", 400.0, 200.0);
    assert_eq!(first, 60.0);
    // 40px of new streaming content: the reader's offset from top is preserved.
    let second = state.anchored_chat_scroll("session-a", 440.0, 200.0);
    assert_eq!(second, 100.0);
    // A user scroll folds the anchored extra into scroll_up.
    state.handle_scroll_at(800.0, 300.0, -30.0);
    assert_eq!(state.scroll_up, 70.0);
    state.jump_latest();
    assert_eq!(state.scroll_up, 0.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn wheel_scrolls_sidebar_settings_inbox_and_worker_sheet() {
    let dir = fresh_dir("wheel-scroll");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let widths = state.layout_widths();
    let clone = state.sessions[0].clone();
    for index in 0..24 {
        let mut extra = clone.clone();
        extra.id = format!("sidebar-extra-{index}");
        extra.title = format!("Sidebar Extra {index}");
        state.sessions.push(extra);
    }
    state.handle_scroll_at(widths.rail + 40.0, 400.0, -40.0);
    assert!(state.sidebar_scroll > 0);
    state.handle_scroll_at(widths.rail + 40.0, 400.0, 40.0);
    assert_eq!(state.sidebar_scroll, 0);

    state.show_center(CenterTab::Settings);
    let x = widths.rail + widths.sidebar + 40.0;
    state.handle_scroll_at(x, 400.0, -80.0);
    assert!(state.settings_scroll > 0.0);
    state.show_center(CenterTab::Inbox);
    for index in 0..40 {
        state.push_inbox("t", &format!("b{index}"), "turn", "s");
    }
    state.handle_scroll_at(x, 400.0, -40.0);
    assert!(state.inbox_scroll > 0);
    assert!(state.inbox_scroll <= state.max_inbox_scroll());

    state.scene_multi_agent();
    state.open_worker_sheet(2);
    state.handle_scroll_at(x, 400.0, -80.0);
    assert!(state.worker_sheet_scroll > 0.0);
    state.close_worker_sheet();
    assert_eq!(state.worker_sheet_scroll, 0.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn context_menu_worker_sheet_split_and_jump_state_work() {
    let dir = fresh_dir("overlays");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_context(640.0, 180.0, Some("file.src/main.rs".into()));
    assert!(state.context_menu.is_some());
    state.close_context_menu();
    assert!(state.context_menu.is_none());

    state.scene_multi_agent();
    state.open_worker_sheet(2);
    assert_eq!(state.worker_sheet, Some(2));
    assert_eq!(state.selected_agent, Some(2));
    state.close_worker_sheet();
    assert_eq!(state.worker_sheet, None);

    state.scroll_up = 120.0;
    state.jump_latest();
    assert_eq!(state.scroll_up, 0.0);

    state.show_center(CenterTab::Chat);
    state.toggle_split_terminal();
    assert!(state.dock().is_split());
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.toggle_split_terminal();
    assert!(!state.dock().is_split());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn split_session_pane_is_read_only_and_keeps_secondary_focus() {
    let dir = fresh_dir("split-session-readonly");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    let ids: Vec<String> = state
        .sessions
        .iter()
        .take(2)
        .map(|session| session.id.clone())
        .collect();
    state.open_tab_in_split_at(
        TabKind::Session(ids[1].clone()),
        PRIMARY_GROUP,
        DockEdge::Right,
    );
    let group = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP)
        .expect("split group");
    let rect = state.dock_geometry_abs().group(group).expect("group rect");
    state.handle_pointer_down(rect.x + rect.w * 0.5, rect.y + 80.0, None);
    assert_eq!(state.focused_group(), group);
    state.draft = "primary draft".into();
    state.cursor = state.draft.len();
    state.handle_key(KeyInput::Text("x".into()));
    assert_eq!(state.focused_group(), group);
    assert_eq!(state.draft, "primary draft");
    assert!(
        state.status.contains("read-only"),
        "status={}",
        state.status
    );
    state.handle_key(KeyInput::Backspace);
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.draft, "primary draft");
    assert!(!state.busy());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn context_menu_swallows_copy_shortcut() {
    let dir = fresh_dir("ctx-copy");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 1,
        lines: vec!["x".into()],
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        search: String::new(),
        search_matches: Vec::new(),
        search_index: 0,
        selected_line: None,
    });
    state.set_focus(FocusArea::Viewer);
    state.status = StatusMessage::info("sentinel");
    state.handle_context(100.0, 100.0, Some("viewer.line.0".into()));
    state.handle_key(KeyInput::Copy);
    assert!(state.context_menu.is_none());
    assert_eq!(state.status, "sentinel");
    let _ = fs::remove_dir_all(&dir);
}
