//! State tests: scrolling, context menus, pointer and focus.

use std::fs;

use super::support::*;
use crate::types::*;
use crate::*;
use lumen_core::dock::{DockEdge, PRIMARY_GROUP};
use lumen_core::tabs::TabKind;
use lumen_input::KeyInput;

#[test]
fn scroll_offsets_are_clamped_to_content() {
    let dir = fresh_dir("scroll-clamp");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.show_center(CenterTab::Settings);
    state.handle_scroll_at(1000.0, 400.0, -10_000.0);
    assert!(state.layout.settings_scroll <= state.max_settings_scroll());
    state.show_center(CenterTab::Inbox);
    state.push_inbox("a", "b", "turn", "s");
    state.push_inbox("c", "d", "turn", "s");
    state.handle_scroll_at(1000.0, 400.0, -10_000.0);
    assert!(state.layout.inbox_scroll <= state.attention.inbox.len());
    state.show_center(CenterTab::Chat);
    let widths = state.layout_widths();
    state.handle_scroll_at(widths.rail + 20.0, 400.0, -10_000.0);
    assert!(state.layout.sidebar_scroll <= state.filtered_sessions().len());
    state.preview.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 10,
        lines: Arc::new(vec!["a".into(), "b".into()]),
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
    assert!(state.preview.viewer_scroll >= 0.0);
    assert!(state.preview.viewer_scroll <= state.max_viewer_scroll());
    for _ in 0..20 {
        state.handle_scroll_at(1000.0, 400.0, -10_000.0);
    }
    assert!(state.transcript.scroll_up.is_finite());
    assert!(state.transcript.scroll_up <= state.max_chat_scroll());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn split_session_pane_is_read_only_and_keeps_secondary_focus() {
    let dir = fresh_dir("split-session-readonly");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    let ids: Vec<String> = state
        .chats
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
    state.composer.draft = "primary draft".into();
    state.composer.caret_to_end();
    state.handle_key(KeyInput::Text("x".into()));
    assert_eq!(state.focused_group(), group);
    assert_eq!(state.composer.draft, "primary draft");
    assert!(
        state.status.contains("read-only"),
        "status={}",
        state.status
    );
    state.handle_key(KeyInput::Backspace);
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.composer.draft, "primary draft");
    assert!(!state.busy());
    let _ = fs::remove_dir_all(&dir);
}
