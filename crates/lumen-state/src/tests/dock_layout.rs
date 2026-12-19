//! State tests: splits, tabs, drag and layout widths.

use std::fs;
use std::sync::mpsc;

use super::support::*;
use crate::dock::*;
use crate::model::*;
use crate::types::*;
use crate::*;
use lumen_core::dock::{DockDropZone, DockEdge, PRIMARY_GROUP, SplitAxis};
use lumen_core::tabs::{TabKind, TabModel};
use lumen_input::KeyInput;

#[test]
fn file_viewer_sidebar_and_sandbox_work() {
    let dir = fresh_dir("viewer");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/main.rs"), "fn main() {}\n// needle line\n");
    let _ = fs::write(dir.join("blob.bin"), [0u8, 1, 2, 255, 65]);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.cwd = dir.to_path_buf();
    state.set_open_files_in_side_panel(true);
    state.show_files();
    assert!(state.inspector_open);
    assert!(state.viewer.is_none());
    wait_for(&mut state, |s| {
        s.file_rows()
            .iter()
            .any(|row| row.path == "src" && row.is_dir)
    });
    state.toggle_dir("src");
    wait_for(&mut state, |s| {
        s.file_rows().iter().any(|row| row.path == "src/main.rs")
    });
    assert_eq!(state.loaded_file_count(), 2);
    state.open_file("src/main.rs");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "src/main.rs")
    });
    assert!(state.inspector_open);
    assert_eq!(state.focus(), FocusArea::Viewer);
    if let Some(viewer) = state.viewer.as_ref() {
        assert!(!viewer.is_binary);
        assert_eq!(viewer.lines.len(), 2);
        assert!(viewer.lines[0].contains("fn main"));
    }
    state.find_in_viewer("needle");
    if let Some(viewer) = state.viewer.as_ref() {
        assert_eq!(viewer.search_matches, vec![1]);
    }
    assert!(state.status.contains("line 2"), "status={}", state.status);
    state.open_file("blob.bin");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "blob.bin")
    });
    if let Some(viewer) = state.viewer.as_ref() {
        assert!(viewer.is_binary);
        assert!(viewer.lines[0].starts_with("00000000"));
        assert!(viewer.lines[0].contains("00 01 02 ff 41"));
    }
    state.open_file("/etc/hosts");
    wait_for(&mut state, |s| s.status.contains("Blocked"));
    assert!(state.status.contains("Blocked"), "status={}", state.status);
    state.open_file("does-not-exist.rs");
    wait_for(&mut state, |s| s.status.contains("not found"));
    assert!(
        state.status.contains("not found"),
        "status={}",
        state.status
    );
    state.handle_key(KeyInput::Escape);
    assert!(state.viewer.is_none());
    assert_eq!(state.focus(), FocusArea::Files);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dragging_only_primary_tab_into_split_is_blocked() {
    let dir = fresh_dir("only-primary-tab");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let id = state
        .sessions
        .first()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    state.replace_tabs(TabModel::new(id.clone()));
    state
        .bench
        .split(TabKind::Terminal, PRIMARY_GROUP, DockEdge::Right);
    let group = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP)
        .expect("split group");
    let rect = state.dock_geometry_abs().group(group).expect("group rect");
    state.handle_pointer_down(540.0, 12.0, Some(format!("tab.session.{id}")));
    state.handle_pointer_move(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    state.handle_pointer_up(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, None);
    assert!(state.tabs().tabs.contains(&TabKind::Session(id.clone())));
    assert!(
        !state
            .dock()
            .group(group)
            .is_some_and(|model| model.tabs.contains(&TabKind::Session(id)))
    );
    assert!(state.status.contains("only primary tab"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn closing_last_tab_reuses_pristine_session_instead_of_piling_up() {
    let (mut state, dir) = fresh_state("close-last");
    state.sessions[0].messages.push(Msg::user("keep me"));
    state.sessions[0].title = "Used".into();
    let used_id = state.sessions[0].id.clone();
    state.sync_open_tabs();
    state.close_tab(&used_id);
    assert_eq!(state.sessions.len(), 2, "first close opens a fresh session");
    let fresh_id = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert_ne!(fresh_id, used_id);
    state.close_tab(&fresh_id);
    assert_eq!(
        state.sessions.len(),
        2,
        "second close reuses the untouched session"
    );
    assert_eq!(state.tabs().tabs.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn closing_primary_tab_through_group_api_matches_close_tab() {
    let (mut state, dir) = fresh_state("close-group-primary");
    state.sessions[0].messages.push(Msg::user("keep me"));
    let id = state.sessions[0].id.clone();
    state.sync_open_tabs();
    state.close_group_tab(PRIMARY_GROUP, &TabKind::Session(id.clone()));
    assert_eq!(
        state.sessions.len(),
        2,
        "tab strip close must behave like Cmd+W"
    );
    assert_eq!(state.tabs().tabs.len(), 1);
    assert!(
        state.sessions.iter().any(|s| s.id == id),
        "closing a tab never deletes the session"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn closing_the_streaming_tab_does_not_stop_the_turn() {
    let (mut state, _dir) = fresh_state("close-streaming");
    state.sessions[0].messages.push(Msg::user("q"));
    state.sessions[0].messages.push(Msg::assistant(""));
    let id = state.sessions[0].id.clone();
    state.sync_open_tabs();
    let (_tx, rx) = mpsc::channel();
    state.script_turn((0, 1), rx);
    state.close_tab(&id);
    assert!(state.busy(), "turn must keep running");
    assert_eq!(state.turn.slot(), Some((0, 1)));
    assert!(state.tabs().tabs.contains(&TabKind::Session(id)));
    // Dropping the state flushes its saves: it must happen before the directory guard removes `dir`.
    drop(state);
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
fn split_tokens_keeps_the_old_shell_token_behavior() {
    assert_eq!(
        toks(r#"--comment "needs review" --workspace-status in-review"#),
        [
            "--comment",
            "needs review",
            "--workspace-status",
            "in-review"
        ]
    );
    assert_eq!(toks(r#"--comment "" -c ''"#), ["--comment", "", "-c", ""]);
    assert_eq!(toks(r#"-c "a 'quoted' b""#), ["-c", "a 'quoted' b"]);
    assert_eq!(toks(r#"-c 'a "quoted" b'"#), ["-c", "a \"quoted\" b"]);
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
fn settings_tab_open_close_and_inbox_tab_toggle() {
    let (mut state, _dir) = fresh_state("flow-special-tabs");
    state.handle_command("/settings");
    assert!(state.tabs().tabs.contains(&TabKind::Settings));
    state.handle_command("/settings close");
    assert!(!state.tabs().tabs.contains(&TabKind::Settings));
    state.toggle_inbox();
    assert!(state.tabs().tabs.contains(&TabKind::Inbox));
    state.toggle_inbox();
    assert!(!state.tabs().tabs.contains(&TabKind::Inbox));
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
    assert_eq!(state.drag.kind(), Some(DragKind::LeftSidebar));
    state.handle_pointer_move(360.0, 120.0);
    assert!((state.sidebar_width - 320.0).abs() < 0.01);
    state.handle_pointer_up(360.0, 120.0, None);
    assert_eq!(state.drag.kind(), None);

    // Inspector seam: x = viewport - inspector width.
    let widths = state.layout_widths();
    let seam = state.viewport.0 - widths.inspector;
    state.handle_pointer_down(seam, 120.0, None);
    assert_eq!(state.drag.kind(), Some(DragKind::RightSidebar));
    state.handle_pointer_move(seam - 40.0, 120.0);
    assert!((state.inspector_width - 390.0).abs() < 0.01);
    state.handle_pointer_up(seam - 40.0, 120.0, None);
    assert_eq!(state.drag.kind(), None);

    // Split seam drag stays within 15..85%.
    state.show_center(CenterTab::Chat);
    state.toggle_split_terminal();
    state.bench.set_root_ratio(0.5);
    state.bench.set_root_ratio(0.5);
    let widths = state.layout_widths();
    let main_start = widths.rail + widths.sidebar;
    let card_w = widths.main - if widths.inspector > 0.0 { 0.0 } else { 6.0 };
    let seam = main_start
        + (card_w - lumen_core::layout::PANE_CARD_GAP) * state.dock().root_ratio()
        + lumen_core::layout::PANE_CARD_GAP * 0.5;
    state.handle_pointer_down(seam, 200.0, None);
    assert_eq!(state.drag.kind(), Some(DragKind::Split));
    state.handle_pointer_move(main_start + (card_w - 6.0) * 0.55, 200.0);
    assert!((state.dock().root_ratio() - 0.55).abs() < 0.02);
    state.handle_pointer_move(main_start - 500.0, 200.0);
    assert!(state.dock().root_ratio() >= 0.35);
    let min_ratio_persisted = state.dock().root_ratio();
    state.handle_pointer_up(0.0, 200.0, None);

    state.save();
    let reloaded = State::new_with_data_dir(dir.to_path_buf());
    assert!((reloaded.sidebar_width - 320.0).abs() < 0.01);
    assert!((reloaded.inspector_width - 390.0).abs() < 0.01);
    assert!(reloaded.dock().is_split());
    assert!((reloaded.dock().root_ratio() - min_ratio_persisted).abs() < 0.02);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tab_drag_reorders_and_selects_dragged_tab() {
    let dir = fresh_dir("tabs");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    state.new_session();
    let ids: Vec<String> = state
        .sessions
        .iter()
        .take(3)
        .map(|s| s.id.clone())
        .collect();
    assert_eq!(ids.len(), 3);
    let mut tabs = TabModel::new(ids[0].clone());
    tabs.open_session(&ids[1]);
    tabs.open_session(&ids[2]);
    state.replace_tabs(tabs);
    state.handle_pointer_down(520.0, 10.0, Some(format!("tab.session.{}", ids[2])));
    assert_eq!(state.tab_drag_tab(), Some(TabKind::Session(ids[2].clone())));
    state.handle_pointer_move(380.0, 10.0);
    state.set_hover(Some(format!("tab.session.{}", ids[0])));
    assert_eq!(state.tab_drop_tab(), Some(TabKind::Session(ids[0].clone())));
    state.handle_pointer_up(380.0, 10.0, Some(format!("tab.session.{}", ids[0])));
    assert_eq!(state.tabs().tabs[0], TabKind::Session(ids[2].clone()));
    assert_eq!(state.tabs().active, TabKind::Session(ids[2].clone()));
    assert_eq!(
        state.active_session().map(|s| s.id.as_str()),
        Some(ids[2].as_str())
    );
    assert_eq!(state.tab_drag_tab(), None);
    assert_eq!(state.tab_drop_tab(), None);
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
    state.open_tab_in_split_at(TabKind::Settings, group_one, DockEdge::Bottom);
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
    state.open_tab_in_split_at(TabKind::Inbox, group_one, DockEdge::Right);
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
        .sessions
        .iter()
        .take(2)
        .map(|s| s.id.clone())
        .collect();
    let mut tabs = TabModel::new(ids[0].clone());
    tabs.open_session(&ids[1]);
    state.replace_tabs(tabs);
    state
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

#[test]
fn primary_tab_strip_drag_and_jitter_never_split() {
    let dir = fresh_dir("primary-tab-drag");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    state.new_session();
    let ids: Vec<String> = state
        .sessions
        .iter()
        .take(3)
        .map(|session| session.id.clone())
        .collect();
    assert_eq!(ids.len(), 3);
    let mut tabs = TabModel::new(ids[0].clone());
    tabs.open_session(&ids[1]);
    tabs.open_session(&ids[2]);
    state.replace_tabs(tabs);
    let rect = state
        .dock_geometry_abs()
        .group(PRIMARY_GROUP)
        .expect("primary rect");
    // Tiny pointer movement stays a click, not a drag.
    state.handle_pointer_down(
        rect.x + 120.0,
        rect.y + 14.0,
        Some(format!("tab.session.{}", ids[2])),
    );
    let order_before = state.tabs().tabs.clone();
    state.handle_pointer_move(rect.x + 122.0, rect.y + 16.0);
    assert_eq!(state.dock_drop(), None);
    assert_eq!(state.tab_drop_tab(), None);
    state.handle_pointer_up(
        rect.x + 122.0,
        rect.y + 16.0,
        Some(format!("tab.session.{}", ids[2])),
    );
    assert!(!state.dock().is_split());
    assert_eq!(state.tabs().tabs, order_before);

    // Dragging inside the primary tab strip is a center target, never a top-edge split.
    state.handle_pointer_down(
        rect.x + 120.0,
        rect.y + 14.0,
        Some(format!("tab.session.{}", ids[2])),
    );
    state.handle_pointer_move(rect.x + 60.0, rect.y + 14.0);
    assert_eq!(state.dock_drop(), Some(DockDropZone::Center(PRIMARY_GROUP)));
    state.set_hover(Some(format!("tab.session.{}", ids[0])));
    assert_eq!(state.tab_drop_tab(), Some(TabKind::Session(ids[0].clone())));
    state.handle_pointer_up(
        rect.x + 60.0,
        rect.y + 14.0,
        Some(format!("tab.session.{}", ids[0])),
    );
    assert!(!state.dock().is_split());
    assert_eq!(state.tabs().tabs[0], TabKind::Session(ids[2].clone()));
    let _ = fs::remove_dir_all(&dir);
}

/// Widen takes everything but a 320 px chat column (window - 320 - occupied, min 220), not a fixed 440/480.
#[test]
fn wide_inspector_fills_the_window_minus_a_320px_chat_column() {
    let (mut state, _dir) = fresh_state("inspector-wide");
    state.set_open_files_in_side_panel(true);
    state.viewport = (1568.0, 1005.0);
    state.sidebar_open = true;
    state.inspector_open = true;
    let narrow = state.layout_widths();
    state.toggle_inspector_wide();
    let wide = state.layout_widths();
    assert!(wide.inspector > 480.0, "{wide:?}");
    assert!((wide.main - 320.0).abs() < 0.01, "{wide:?}");
    assert_eq!(
        wide.rail + wide.sidebar + wide.inspector + wide.main,
        1568.0
    );
    assert!(wide.inspector > narrow.inspector);
    state.toggle_inspector_wide();
    assert_eq!(state.layout_widths().inspector, narrow.inspector);
}
