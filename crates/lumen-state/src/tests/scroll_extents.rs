//! Scroll limits come from one geometry: every row reachable, no dead zone after an overscroll.

use super::support::*;
use crate::types::{CenterTab, FocusArea};
use crate::*;
use lumen_core::layout::{self, INBOX_SCROLL_STEP};

fn inbox_state(tag: &str, size: (f32, f32), items: usize) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    state.handle_resize(size.0, size.1);
    state.show_center(CenterTab::Inbox);
    for index in 0..items {
        state.push_inbox("title", &format!("b{index}"), "turn", "s");
    }
    (state, dir)
}

#[test]
fn every_inbox_row_is_reachable_at_max_scroll() {
    for size in [(900.0, 640.0), (1568.0, 1005.0), (1512.0, 948.0)] {
        let (mut state, _dir) = inbox_state("inbox-reach", size, 30);
        let content = layout::inbox_content_height(std::iter::repeat_n(1, 30));
        let view = layout::page_view_height(size.1.max(640.0) - layout::MENU_BAR_H);
        state.handle_scroll_at(size.0 * 0.6, 400.0, -1_000_000.0);
        let max = state.inbox_scroll;
        assert_eq!(max, state.max_inbox_scroll());
        // The last pixel of the last row is in view at max scroll...
        assert!(
            max as f32 * INBOX_SCROLL_STEP + view >= content,
            "{size:?}: last rows hidden (max {max}, content {content}, view {view})"
        );
        // ...and one step less would hide it: no dead zone past the end.
        assert!(
            (max.saturating_sub(1)) as f32 * INBOX_SCROLL_STEP + view < content,
            "{size:?}: scroll range too long"
        );
    }
    let (mut state, _dir) = inbox_state("inbox-1512", (1512.0, 948.0), 30);
    state.handle_scroll_at(900.0, 400.0, -1_000_000.0);
    assert_eq!(
        state.inbox_scroll, 54,
        "audit: 77 + 30 * 76.5 - 863 = 1509px"
    );
}

#[test]
fn measured_inbox_extent_overrides_the_estimate() {
    let (state, _dir) = inbox_state("inbox-measured", (1568.0, 1005.0), 30);
    state.report_scroll_extent(ScrollRegion::Inbox, 1000.0, 400.0);
    assert_eq!(state.max_inbox_scroll(), 22);
}

#[test]
fn viewer_scroll_range_is_content_minus_view() {
    let (mut state, _dir) = fresh_state("viewer-range");
    state.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 1,
        lines: (0..400).map(|i| format!("line {i}")).collect(),
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        search: String::new(),
        search_matches: Vec::new(),
        search_index: 0,
        selected_line: None,
    });
    let total = 400.0 * layout::VIEWER_ROW_H;
    let max = state.max_viewer_scroll();
    assert!(max > 0.0 && max < total, "range, not total: {max}");
    state.report_viewer_extent("a.txt", 1600.0, 845.0);
    assert_eq!(state.max_viewer_scroll(), 755.0);
    // A report for another file is ignored.
    state.report_viewer_extent("other.txt", 5000.0, 100.0);
    assert_eq!(state.max_viewer_scroll(), 755.0);
    state.set_focus(FocusArea::Viewer);
    state.handle_scroll(-1_000_000.0);
    assert_eq!(state.viewer_scroll, 755.0);
    state.handle_scroll(100.0);
    assert_eq!(state.viewer_scroll, 655.0, "no dead zone after overscroll");
}

#[test]
fn chat_scroll_clamps_to_the_measured_transcript() {
    let (mut state, _dir) = fresh_state("chat-measured");
    let id = state.sessions[state.active].id.clone();
    state.anchored_chat_scroll(&id, 1000.0, 400.0);
    state.set_focus(FocusArea::Chat);
    state.handle_scroll(-1_000_000.0);
    assert_eq!(state.max_chat_scroll(), 600.0);
    state.handle_scroll(-1_000_000.0);
    assert_eq!(
        state.scroll_up, 0.0,
        "wheel down from the top never goes negative"
    );
    state.handle_scroll(1_000_000.0);
    assert_eq!(
        state.scroll_up, 600.0,
        "wheel up stops at the oldest message"
    );
    state.handle_scroll(-100.0);
    assert_eq!(state.scroll_up, 500.0, "the first wheel back moves at once");
}

#[test]
fn chat_scroll_estimate_follows_message_length() {
    let (mut state, _dir) = fresh_state("chat-estimate");
    let empty = state.max_chat_scroll();
    let active = state.active;
    for _ in 0..40 {
        state.sessions[active]
            .messages
            .push(Msg::assistant("word ".repeat(120)));
    }
    assert!(state.max_chat_scroll() > empty);
    assert!(
        state.max_chat_scroll() < 40.0 * 20.0 * 12.0,
        "not a 4x guess"
    );
}

#[test]
fn settings_scroll_is_bounded_by_page_content() {
    let (mut state, _dir) = fresh_state("settings-bound");
    state.handle_resize(1512.0, 948.0);
    state.show_center(CenterTab::Settings);
    state.handle_scroll_at(900.0, 400.0, -1_000_000.0);
    assert_eq!(state.settings_scroll, state.max_settings_scroll());
    assert!(state.settings_scroll < 1000.0, "{}", state.settings_scroll);
    state.report_scroll_extent(ScrollRegion::Settings, 1350.0, 889.0);
    state.handle_scroll_at(900.0, 400.0, -1_000_000.0);
    assert_eq!(state.settings_scroll, 461.0);
}

#[test]
fn sidebar_slots_use_the_real_four_px_gap() {
    let (mut state, _dir) = fresh_state("sidebar-slots");
    state.handle_resize(900.0, 640.0);
    let clone = state.sessions[0].clone();
    for index in 0..10 {
        let mut extra = clone.clone();
        extra.id = format!("extra-{index}");
        extra.title = format!("Extra {index}");
        state.sessions.push(extra);
    }
    let plan = state.sidebar_plan(state.sidebar_height());
    assert!(
        plan.session_slots >= 3,
        "audit: slots {}",
        plan.session_slots
    );
    assert!(plan.show_overflow);
    assert_eq!(
        state.max_sidebar_scroll(),
        state.sessions.len() - plan.session_slots
    );
}

#[test]
fn pressing_the_search_field_keeps_the_query() {
    let (mut state, _dir) = fresh_state("search-focus");
    state.start_search();
    state.search = "abc".into();
    state.focus_search();
    assert!(state.searching);
    assert_eq!(state.search, "abc");
    state.clear_search();
    assert!(state.searching);
    assert_eq!(state.search, "");
}

#[test]
fn orphan_inbox_entry_keeps_tab_and_pane_consistent() {
    let (mut state, _dir) = fresh_state("inbox-orphan");
    state.push_inbox("gone", "body", "turn", "deleted-session");
    state.open_inbox();
    state.select_inbox_entry(0);
    assert_eq!(state.center_tab(), CenterTab::Inbox);
    assert_eq!(state.status, "That session no longer exists");
}

#[test]
fn escape_stops_a_busy_turn_before_clearing_the_filter() {
    use lumen_input::KeyInput;
    let (mut state, _dir) = fresh_state("esc-busy-filter");
    state.search = "abc".into();
    state.simulate_turn(None);
    state.handle_key(KeyInput::Escape);
    assert!(!state.busy(), "first Esc stops the turn");
    assert_eq!(state.search, "abc");
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.search, "");
}
