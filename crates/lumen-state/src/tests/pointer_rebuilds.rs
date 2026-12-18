//! Rebuild accounting for `State::handle_pointer_move`.
//!
//! The host used to rebuild the view after every pointer move (`on_pointer_move`).
//! It now rebuilds only when the handler returns true. `moves` below is therefore the
//! old rebuild count; the returned number is the new one.

use lumen_core::dock::{DockDropZone, PRIMARY_GROUP};
use lumen_core::tabs::{TabKind, TabModel};

use super::support::*;
use crate::types::DragKind;
use crate::*;

/// Feed `points` to the handler; return (moves, rebuilds requested).
fn drive(state: &mut State, points: &[(f32, f32)]) -> (usize, usize) {
    let rebuilds = points
        .iter()
        .filter(|(x, y)| state.handle_pointer_move(*x, *y))
        .count();
    (points.len(), rebuilds)
}

#[test]
fn idle_pointer_drift_requests_no_rebuild() {
    let (mut state, _dir) = fresh_state("ptr-idle");
    let points: Vec<(f32, f32)> = (0..500)
        .map(|i| (400.0 + (i % 97) as f32, 300.0 + (i % 53) as f32))
        .collect();
    let (moves, rebuilds) = drive(&mut state, &points);
    println!("idle drift: {moves} moves, before {moves} rebuilds, after {rebuilds}");
    assert_eq!(rebuilds, 0);
    // The pointer position is still tracked even though nothing was rebuilt.
    assert_eq!(state.pointer, *points.last().unwrap_or(&(0.0, 0.0)));
}

#[test]
fn sidebar_drag_rebuilds_only_when_the_width_changes() {
    let (mut state, _dir) = fresh_state("ptr-sidebar");
    state.handle_pointer_down(320.0, 120.0, None);
    assert_eq!(state.drag.kind(), Some(DragKind::LeftSidebar));
    // 40 distinct widths, then 60 more moves pinned at the minimum width.
    let mut points: Vec<(f32, f32)> = (0..40).map(|i| (330.0 + i as f32, 120.0)).collect();
    points.extend((0..60).map(|i| (0.0 - i as f32, 120.0)));
    let (moves, rebuilds) = drive(&mut state, &points);
    println!("sidebar drag: {moves} moves, before {moves} rebuilds, after {rebuilds}");
    // 40 widening moves + the first move onto the clamp; the 59 pinned repeats are free.
    assert_eq!(rebuilds, 41);
    assert_eq!(state.sidebar_width, lumen_core::layout::LEFT_SIDEBAR_MIN);
}

#[test]
fn inspector_drag_rebuilds_only_when_the_width_changes() {
    let (mut state, _dir) = fresh_state("ptr-inspector");
    let widths = state.layout_widths();
    let seam = state.viewport.0 - widths.inspector;
    state.handle_pointer_down(seam, 120.0, None);
    assert_eq!(state.drag.kind(), Some(DragKind::RightSidebar));
    let points: Vec<(f32, f32)> = (0..20)
        .map(|i| (seam - i as f32, 120.0))
        .chain((0..20).map(|_| (seam - 19.0, 120.0)))
        .collect();
    let (_, rebuilds) = drive(&mut state, &points);
    // Move 0 lands on the current width (no change); moves 1..=19 widen; repeats are free.
    assert_eq!(rebuilds, 19);
}

#[test]
fn seam_drag_rebuilds_only_when_the_ratio_changes() {
    let (mut state, _dir) = fresh_state("ptr-seam");
    state.toggle_split_terminal();
    state.bench.set_root_ratio(0.5);
    state.bench.set_root_ratio(0.5);
    let widths = state.layout_widths();
    let main_start = widths.rail + widths.sidebar;
    let card_w = widths.main - if widths.inspector > 0.0 { 0.0 } else { 6.0 };
    let gap = lumen_core::layout::PANE_CARD_GAP;
    let seam = main_start + (card_w - gap) * state.dock().root_ratio() + gap * 0.5;
    state.handle_pointer_down(seam, 200.0, None);
    assert_eq!(state.drag.kind(), Some(DragKind::Split));
    let mut points: Vec<(f32, f32)> = (1..=30).map(|i| (seam + i as f32, 200.0)).collect();
    // Hold still (same x, jittering y): the ratio cannot change.
    points.extend((0..30).map(|i| (seam + 30.0, 200.0 + (i % 5) as f32)));
    let (moves, rebuilds) = drive(&mut state, &points);
    println!("seam drag: {moves} moves, before {moves} rebuilds, after {rebuilds}");
    assert_eq!(rebuilds, 30);
}

#[test]
fn tab_drag_rebuilds_for_threshold_exit_and_preview_changes_only() {
    let (mut state, _dir) = fresh_state("ptr-tab");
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
    state.handle_pointer_down(
        rect.x + 120.0,
        rect.y + 14.0,
        Some(format!("tab.session.{}", ids[2])),
    );
    assert_eq!(state.tab_drag_tab(), Some(TabKind::Session(ids[2].clone())));
    // Inside the 6px click threshold nothing is previewed.
    let (_, small) = drive(
        &mut state,
        &[
            (rect.x + 121.0, rect.y + 14.0),
            (rect.x + 122.0, rect.y + 16.0),
        ],
    );
    assert_eq!(small, 0);
    // Leaving the threshold shows the drop preview once; staying in the same zone is free.
    let inside: Vec<(f32, f32)> = (0..25)
        .map(|i| (rect.x + 60.0 + i as f32, rect.y + 14.0))
        .collect();
    let (moves, rebuilds) = drive(&mut state, &inside);
    println!("tab drag: {moves} moves, before {moves} rebuilds, after {rebuilds}");
    assert_eq!(state.dock_drop(), Some(DockDropZone::Center(PRIMARY_GROUP)));
    assert_eq!(rebuilds, 1);
}

#[test]
fn visible_tooltip_follows_the_pointer_and_hidden_one_does_not() {
    let (mut state, _dir) = fresh_state("ptr-tooltip");
    state.set_hover(Some("tab.new".into()));
    assert!(!state.handle_pointer_move(500.0, 300.0), "no tooltip yet");
    state.prime_tooltip();
    assert!(state.tooltip_ready());
    assert!(
        state.handle_pointer_move(510.0, 305.0),
        "tooltip must re-anchor"
    );
    assert!(
        !state.handle_pointer_move(510.0, 305.0),
        "same spot: nothing moved"
    );
    // An open context menu suppresses the tooltip, so pointer motion is free again.
    state.handle_context(200.0, 200.0, Some("tab.new".into()));
    if state.context_menu.is_some() {
        assert!(!state.handle_pointer_move(520.0, 310.0));
    }
}
