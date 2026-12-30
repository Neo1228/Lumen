//! State tests: splits, tabs, drag and layout widths.

use std::fs;

use super::support::*;
use crate::dock::*;
use crate::model::*;
use crate::types::*;
use crate::*;
use lumen_core::dock::{DockDropZone, DockEdge, PRIMARY_GROUP, SplitAxis};
use lumen_core::tabs::{TabKind, TabModel};

#[test]
fn closing_last_tab_reuses_pristine_session_instead_of_piling_up() {
    let (mut state, dir) = fresh_state("close-last");
    state.chats.sessions[0].messages.push(Msg::user("keep me"));
    state.chats.sessions[0].title = "Used".into();
    let used_id = state.chats.sessions[0].id.clone();
    state.sync_open_tabs();
    state.close_tab(&used_id);
    assert_eq!(
        state.chats.sessions.len(),
        2,
        "first close opens a fresh session"
    );
    let fresh_id = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert_ne!(fresh_id, used_id);
    state.close_tab(&fresh_id);
    assert_eq!(
        state.chats.sessions.len(),
        2,
        "second close reuses the untouched session"
    );
    assert_eq!(state.tabs().tabs.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn split_tokens_keeps_the_old_quoted_token_behavior() {
    assert_eq!(toks("  a   b\tc  "), ["a", "b", "c"]);
    assert_eq!(
        toks(r#"add "my file.txt" 'x y'"#),
        ["add", "my file.txt", "x y"]
    );
    assert_eq!(toks(r"my\ file other"), ["my file", "other"]);
    assert_eq!(toks(r#"say \"hi\""#), ["say", "\"hi\""]);
    assert_eq!(toks(r#""a \"b\" c""#), ["a \"b\" c"]);
    assert_eq!(toks(r"'a\ b'"), [r"a\ b"], "single quotes are literal");
    assert_eq!(toks(r"a\\b"), [r"a\b"]);
    assert_eq!(toks("a'b c'd"), ["ab cd"]);
}

#[test]
fn split_tokens_edge_cases_are_defined() {
    assert!(toks("").is_empty());
    assert!(toks("   \t ").is_empty());
    assert_eq!(
        toks(r#"open "unterminated path"#),
        ["open", "unterminated path"]
    );
    assert_eq!(
        toks(r"C:\work\src"),
        [r"C:\work\src"],
        "Windows paths survive"
    );
    assert_eq!(toks(r"trailing\"), [r"trailing\"]);
    assert_eq!(
        toks("unicode 한글 \"공백 있음\""),
        ["unicode", "한글", "공백 있음"]
    );
}

#[test]
fn layout_widths_resize_drag_and_persistence_work() {
    let dir = fresh_dir("resize");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let widths = state.layout_widths();
    assert_eq!(widths.rail, 40.0);
    assert_eq!(widths.sidebar, 280.0);
    assert_eq!(widths.inspector, 350.0);
    assert_eq!(widths.main, 898.0);

    // Left sidebar seam: x = rail + sidebar width.
    state.handle_pointer_down(320.0, 120.0, None);
    assert_eq!(state.layout.drag.kind(), Some(DragKind::LeftSidebar));
    state.handle_pointer_move(360.0, 120.0);
    assert!((state.layout.sidebar_width - 320.0).abs() < 0.01);
    state.handle_pointer_up(360.0, 120.0, None);
    assert_eq!(state.layout.drag.kind(), None);

    // Inspector seam: x = viewport - inspector width.
    let widths = state.layout_widths();
    let seam = state.layout.viewport.0 - widths.inspector;
    state.handle_pointer_down(seam, 120.0, None);
    assert_eq!(state.layout.drag.kind(), Some(DragKind::RightSidebar));
    state.handle_pointer_move(seam - 40.0, 120.0);
    assert!((state.layout.inspector_width - 390.0).abs() < 0.01);
    state.handle_pointer_up(seam - 40.0, 120.0, None);
    assert_eq!(state.layout.drag.kind(), None);

    // Split seam drag stays within 15..85%.
    state.show_center(CenterTab::Chat);
    state.toggle_split_terminal();
    state.layout.bench.set_root_ratio(0.5);
    state.layout.bench.set_root_ratio(0.5);
    let widths = state.layout_widths();
    let main_start = widths.rail + widths.sidebar;
    let card_w = widths.main - if widths.inspector > 0.0 { 0.0 } else { 6.0 };
    let seam = main_start
        + (card_w - lumen_core::layout::PANE_CARD_GAP) * state.dock().root_ratio()
        + lumen_core::layout::PANE_CARD_GAP * 0.5;
    state.handle_pointer_down(seam, 200.0, None);
    assert_eq!(state.layout.drag.kind(), Some(DragKind::Split));
    state.handle_pointer_move(main_start + (card_w - 6.0) * 0.55, 200.0);
    assert!((state.dock().root_ratio() - 0.55).abs() < 0.02);
    state.handle_pointer_move(main_start - 500.0, 200.0);
    assert!(state.dock().root_ratio() >= 0.35);
    let min_ratio_persisted = state.dock().root_ratio();
    state.handle_pointer_up(0.0, 200.0, None);

    state.save();
    let reloaded = State::new_with_data_dir(dir.to_path_buf());
    assert!((reloaded.layout.sidebar_width - 320.0).abs() < 0.01);
    assert!((reloaded.layout.inspector_width - 390.0).abs() < 0.01);
    assert!(reloaded.dock().is_split());
    assert!((reloaded.dock().root_ratio() - min_ratio_persisted).abs() < 0.02);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nested_split_respects_minimum_pane_dimensions() {
    let dir = fresh_dir("dock-min");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.open_tab_in_split(TabKind::Terminal, SplitAxis::Horizontal);
    let group_one = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP)
        .expect("secondary group");
    state.open_tab_in_split_at(TabKind::PullRequest, group_one, DockEdge::Bottom);
    let geometry = state.dock_geometry_abs();
    let right = geometry.group(group_one).expect("right group rect");
    assert!(right.w < MIN_SPLIT_PANE_W * 2.0 + lumen_core::layout::PANE_CARD_GAP);
    let before = state.dock().leaf_groups();
    state.toggle_group_axis(group_one);
    assert!(state.status.contains("too narrow"));
    assert_eq!(
        state.dock().parent_axis(group_one),
        Some(SplitAxis::Vertical)
    );
    assert_eq!(state.dock().leaf_groups(), before);
    let chat = state.tabs().active.clone();
    state.open_tab_in_split_at(chat, group_one, DockEdge::Right);
    assert!(state.status.contains("too narrow"));
    assert_eq!(state.dock().leaf_groups(), before);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dock_split_drag_cross_pane_and_persistence_work() {
    let dir = fresh_dir("dock-drag");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    let ids: Vec<String> = state
        .chats
        .sessions
        .iter()
        .take(2)
        .map(|s| s.id.clone())
        .collect();
    let mut tabs = TabModel::new(ids[0].clone());
    tabs.open_session(&ids[1]);
    state.replace_tabs(tabs);
    state
        .layout
        .bench
        .split(TabKind::Terminal, PRIMARY_GROUP, DockEdge::Right);
    let (primary, secondary) = state.dock_pane_rects().unwrap();
    assert!(primary.2 > 0.0 && secondary.2 > 0.0);
    assert!(state.dock().is_split());

    // Drag the secondary terminal tab back over the primary pane.
    let group_one = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP)
        .unwrap();
    state.handle_pointer_down(
        secondary.0 + 20.0,
        secondary.1 + 12.0,
        Some(format!("dock.{group_one}.tab.terminal")),
    );
    assert_eq!(state.tab_drag_tab(), Some(TabKind::Terminal));
    assert!(state.tab_drag_secondary());
    state.handle_pointer_move(primary.0 + 40.0, primary.1 + 60.0);
    assert_eq!(state.dock_drop(), Some(DockDropZone::Center(PRIMARY_GROUP)));
    state.handle_pointer_up(primary.0 + 40.0, primary.1 + 60.0, None);
    assert!(!state.dock().is_split());
    assert!(!state.dock().is_split());
    assert!(state.tabs().tabs.contains(&TabKind::Terminal));

    // Close and create a horizontal split by dropping a tab on the right edge.
    state.close_tab(&ids[1]);
    if state
        .tabs()
        .tabs
        .iter()
        .any(|tab| *tab == TabKind::Session(ids[1].clone()))
    {
        state.close_tab(&ids[1]);
    }
    state.handle_pointer_down(540.0, 12.0, Some(format!("tab.session.{}", ids[0])));
    assert_eq!(state.tab_drag_tab(), Some(TabKind::Session(ids[0].clone())));
    let widths = state.layout_widths();
    let card_x = widths.rail + widths.sidebar;
    let card_w = widths.main - if widths.inspector > 0.0 { 0.0 } else { 6.0 };
    let drop_x = card_x + card_w - 8.0;
    let drop_y = lumen_core::layout::APP_HEADER_H + 120.0;
    state.handle_pointer_move(drop_x, drop_y);
    assert_eq!(
        state.dock_drop(),
        Some(DockDropZone::Edge(PRIMARY_GROUP, DockEdge::Right))
    );
    state.handle_pointer_up(drop_x, drop_y, None);
    assert!(state.dock().is_split());
    assert_eq!(state.dock().root_axis(), SplitAxis::Horizontal);
    assert_eq!(state.tab_drag_tab(), None);

    // Persist and reload.
    state.save();
    let reloaded = State::new_with_data_dir(dir.to_path_buf());
    assert!(reloaded.dock().is_split());
    assert_eq!(reloaded.dock().root_axis(), SplitAxis::Horizontal);
    let _ = fs::remove_dir_all(&dir);
}
