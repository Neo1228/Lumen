//! Round 9 state regressions.

use std::fs;

use super::round7::selection_state;
use super::support::*;
use crate::*;

fn repo(tag: &str, head: &str) -> TestDir {
    let root = fresh_dir(tag);
    let _ = fs::create_dir_all(root.join(".git"));
    let _ = fs::write(root.join(".git/HEAD"), head);
    root
}

#[test]
fn head_parsing_branch_detached_and_outside() {
    let root = repo("wi-head", "ref: refs/heads/feature/x\n");
    assert_eq!(
        workspace_info::read_head(&root).as_deref(),
        Some("feature/x")
    );
    let nested = root.join("a/b");
    let _ = fs::create_dir_all(&nested);
    assert_eq!(
        workspace_info::read_head(&nested).as_deref(),
        Some("feature/x"),
        "walks up"
    );
    let sha = "0123456789abcdef0123456789abcdef01234567";
    let _ = fs::write(root.join(".git/HEAD"), format!("{sha}\n"));
    assert_eq!(workspace_info::read_head(&root).as_deref(), Some("0123456"));
    assert!(is_detached_head("0123456") && !is_detached_head("main"));
    let _ = fs::write(root.join(".git/HEAD"), "garbage");
    assert_eq!(workspace_info::read_head(&root), None);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn linked_worktree_git_file_is_followed() {
    let root = fresh_dir("wi-linked");
    let git_dir = root.join("main/.git/worktrees/w");
    let _ = fs::create_dir_all(&git_dir);
    let _ = fs::write(git_dir.join("HEAD"), "ref: refs/heads/wt\n");
    let work = root.join("w");
    let _ = fs::create_dir_all(&work);
    let _ = fs::write(
        work.join(".git"),
        format!("gitdir: {}\n", git_dir.display()),
    );
    assert_eq!(workspace_info::read_head(&work).as_deref(), Some("wt"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn branch_is_read_off_thread_cached_and_follows_checkouts() {
    let (mut state, dir) = fresh_state("wi-state");
    let ws = dir.join("workspace");
    let _ = fs::create_dir_all(ws.join(".git"));
    let _ = fs::write(ws.join(".git/HEAD"), "ref: refs/heads/main\n");
    assert_eq!(state.workspace_branch(), None, "nothing read yet");
    wait_for(&mut state, |s| s.workspace_branch().is_some());
    assert_eq!(state.workspace_branch().as_deref(), Some("main"));
    // A checkout is picked up on the next re-check.
    let _ = fs::write(ws.join(".git/HEAD"), "ref: refs/heads/dev\n");
    state.expire_branch_cache();
    wait_for(&mut state, |s| {
        s.workspace_branch().as_deref() == Some("dev")
    });
    assert_eq!(state.workspace_branch().as_deref(), Some("dev"));
    // Switching to a folder without a repository clears it.
    let plain = dir.join("plain");
    let _ = fs::create_dir_all(&plain);
    state.set_workspace(&plain);
    wait_for(&mut state, |s| s.workspace_branch().is_none());
    assert_eq!(state.workspace_branch(), None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn host_label_resolves_in_the_background() {
    let (mut state, dir) = fresh_state("wi-host");
    assert_eq!(state.host_label(), "");
    wait_for(&mut state, |s| !s.host_label().is_empty());
    assert!(!state.host_label().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

fn press(state: &mut State, x: f32, y: f32, shift: bool, clicks: u8) {
    state.handle_pointer_down_ext(lumen_input::PointerDown {
        x,
        y,
        key: None,
        mods: lumen_input::ChordMods {
            shift,
            alt: false,
            cmd: false,
        },
        clicks,
    });
    state.handle_pointer_up(x, y, None);
}

#[test]
fn double_click_selects_the_word_and_triple_click_the_paragraph() {
    let (mut state, dir) = selection_state("r9-multiclick");
    // msg0 "hello world": chars are 10px wide from x=100; x=165 is inside "world".
    press(&mut state, 165.0, 5.0, false, 2);
    assert_eq!(state.chat_selection_text().as_deref(), Some("world"));
    press(&mut state, 125.0, 5.0, false, 2);
    assert_eq!(state.chat_selection_text().as_deref(), Some("hello"));
    // msg1 line 2 is the second paragraph "second para"; triple click takes all of it.
    press(&mut state, 140.0, 65.0, false, 3);
    assert_eq!(state.chat_selection_text().as_deref(), Some("second para"));
    press(&mut state, 140.0, 45.0, false, 3);
    assert_eq!(state.chat_selection_text().as_deref(), Some("bold text"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn shift_click_extends_the_transcript_selection_from_its_anchor() {
    let (mut state, dir) = selection_state("r9-shift");
    press(&mut state, 125.0, 5.0, false, 2); // "hello" = 0..5
    assert_eq!(state.chat_selection_text().as_deref(), Some("hello"));
    press(&mut state, 400.0, 5.0, true, 1); // shift-click past the end of msg0
    assert_eq!(state.chat_selection_text().as_deref(), Some("hello world"));
    press(&mut state, 145.0, 65.0, true, 1);
    assert_eq!(
        state.chat_selection_text().as_deref(),
        Some("hello world\n\nbold text\n\nsecon")
    );
    // Without shift the old selection is replaced.
    press(&mut state, 125.0, 5.0, false, 1);
    assert!(!state.has_chat_selection());
    let _ = fs::remove_dir_all(&dir);
}

// ---- #25 closing a split pane -----------------------------------------------------------------

use lumen_core::dock::{DockEdge, DockLayout, PRIMARY_GROUP, SplitAxis};
use lumen_core::tabs::TabKind;

fn leaf(group: u32) -> Box<DockLayout> {
    Box::new(DockLayout::Leaf { group })
}

fn split(axis: SplitAxis, first: Box<DockLayout>, second: Box<DockLayout>) -> Box<DockLayout> {
    Box::new(DockLayout::Split {
        id: 1,
        axis,
        ratio: 0.5,
        first,
        second,
    })
}

#[test]
fn closed_group_hands_focus_to_the_sibling_touching_the_freed_edge() {
    let next = |layout: &DockLayout, closed: u32| layout.closed_group_successor(closed);
    // [0 | 1]: the sibling is the other leaf either way.
    let two = split(SplitAxis::Horizontal, leaf(0), leaf(1));
    assert_eq!(next(&two, 1), Some(0));
    assert_eq!(next(&two, 0), Some(1));
    // [0 | [1 / 2]] closing 0 (first): the sibling is a vertical split, reading order -> 1.
    let nested = split(
        SplitAxis::Horizontal,
        leaf(0),
        split(SplitAxis::Vertical, leaf(1), leaf(2)),
    );
    assert_eq!(next(&nested, 0), Some(1));
    // [[1 | 2] | 0] closing 0 (second): same axis, freed edge is the right one -> 2.
    let left = split(
        SplitAxis::Horizontal,
        split(SplitAxis::Horizontal, leaf(1), leaf(2)),
        leaf(0),
    );
    assert_eq!(next(&left, 0), Some(2));
    // [[1 / 2] | 0] closing 0: orthogonal sibling -> reading order -> 1.
    let ortho = split(
        SplitAxis::Horizontal,
        split(SplitAxis::Vertical, leaf(1), leaf(2)),
        leaf(0),
    );
    assert_eq!(next(&ortho, 0), Some(1));
    assert_eq!(next(&leaf(0), 0), None);
}

fn split_state(tag: &str) -> (State, TestDir, u32, u32) {
    let (mut state, dir) = fresh_state(tag);
    state.new_session();
    state.open_tab_in_split_at(TabKind::Settings, PRIMARY_GROUP, DockEdge::Right);
    let right = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|g| *g != PRIMARY_GROUP)
        .expect("split group");
    state.open_tab_in_split_at(TabKind::Inbox, right, DockEdge::Bottom);
    let below = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|g| *g != PRIMARY_GROUP && *g != right)
        .expect("second split group");
    (state, dir, right, below)
}

#[test]
fn closing_the_focused_pane_closes_its_tabs_and_focuses_the_neighbour() {
    let (mut state, dir, right, below) = split_state("r9-close-pane");
    assert_eq!(state.focused_group(), below, "a new split takes focus");
    let primary_tabs = state.tabs().tabs.clone();
    state.close_dock_group(below);
    assert_eq!(
        state.focused_group(),
        right,
        "the sibling above takes focus"
    );
    assert!(
        !state.tabs().tabs.contains(&TabKind::Inbox),
        "the pane's tab is closed, not merged into the primary tabs"
    );
    assert_eq!(state.tabs().tabs, primary_tabs);
    state.close_dock_group(right);
    assert_eq!(state.focused_group(), PRIMARY_GROUP);
    assert_eq!(state.dock().leaf_groups(), [PRIMARY_GROUP]);
    assert!(!state.tabs().tabs.contains(&TabKind::Settings));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn closing_an_unfocused_pane_keeps_focus_where_it_was() {
    let (mut state, dir, right, below) = split_state("r9-close-other");
    state.set_focused_group(PRIMARY_GROUP);
    state.close_dock_group(right);
    assert_eq!(state.focused_group(), PRIMARY_GROUP);
    assert!(state.dock().group(below).is_some());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn line_count_is_the_same_in_the_viewer_and_in_edit_mode() {
    let (mut state, dir) = editing_state("r9-linecount", "one\ntwo\nthree\n");
    // The editor draws an extra caret row after a trailing newline; the file still has 3 lines.
    assert_eq!(state.viewer.as_ref().map(|v| v.lines.len()), Some(3));
    state.handle_key(lumen_input::KeyInput::Text("x".into()));
    assert_eq!(state.viewer.as_ref().map(|v| v.lines.len()), Some(3));
    state.handle_key(lumen_input::KeyInput::Newline);
    assert_eq!(state.viewer.as_ref().map(|v| v.lines.len()), Some(4));
    state.handle_key(lumen_input::KeyInput::Escape);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn session_context_menu_is_keyboard_navigable() {
    use lumen_input::KeyInput;
    let (mut state, dir) = fresh_state("r9-menu-keys");
    state.new_session();
    state.new_session();
    state.select_session(1);
    state.handle_context(10.0, 10.0, Some("session.0".into()));
    assert_eq!(state.input().context_menu_index, None);
    state.handle_key(KeyInput::Up);
    assert_eq!(
        state.input().context_menu_index,
        Some(6),
        "wraps to the last row"
    );
    state.handle_key(KeyInput::Down);
    assert_eq!(state.input().context_menu_index, Some(0));
    assert!(
        state.input().context_menu.is_some(),
        "arrows keep the menu open"
    );
    state.handle_key(KeyInput::Enter);
    assert!(state.input().context_menu.is_none());
    assert_eq!(state.active_index(), 0, "Open ran");
    // Tab menus use the same model: arrows navigate, Escape closes.
    state.handle_context(10.0, 10.0, Some("tab.settings".into()));
    state.handle_key(KeyInput::Down);
    assert_eq!(state.input().context_menu_index, Some(0));
    assert!(state.input().context_menu.is_some());
    state.handle_key(KeyInput::Escape);
    assert!(state.input().context_menu.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn escape_clears_a_filter_left_applied_by_enter() {
    use lumen_input::KeyInput;
    let (mut state, dir) = fresh_state("r9-esc-filter");
    state.start_search();
    state.handle_key(KeyInput::Text("abc".into()));
    state.handle_key(KeyInput::Enter);
    assert!(!state.searching && state.search == "abc");
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.search, "");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn workspace_command_switches_folder_and_lists_recents() {
    let (mut state, dir) = fresh_state("r9-workspace-cmd");
    let other = dir.join("other");
    let _ = fs::create_dir_all(&other);
    state.handle_command("/workspace ../other");
    assert_eq!(
        state.cwd,
        fs::canonicalize(&other).unwrap_or_else(|_| other.clone())
    );
    state.handle_command("/workspace /definitely/missing");
    assert!(
        state.status.starts_with("Not a directory"),
        "{}",
        state.status
    );
    state.handle_command("/workspace");
    let last = state
        .active_session()
        .and_then(|s| s.messages.last())
        .map(|m| m.text.clone())
        .unwrap_or_default();
    assert!(last.starts_with("Workspace: "), "{last}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn composer_row_reserves_the_footer_below_the_card() {
    use crate::composer_field::{CARD_CHROME_H, COMPOSER_FOOTER_H, ROW_CHROME_H};
    let (state, dir) = fresh_state("r9-footer-h");
    let geometry = state.composer_geometry(700.0, 800.0);
    assert_eq!(COMPOSER_FOOTER_H, 26.0, "mt-1 + h-5.5 = 4 + 22");
    assert_eq!(
        geometry.row_h(),
        geometry.field_h + CARD_CHROME_H + ROW_CHROME_H + COMPOSER_FOOTER_H
    );
    let _ = fs::remove_dir_all(&dir);
}
