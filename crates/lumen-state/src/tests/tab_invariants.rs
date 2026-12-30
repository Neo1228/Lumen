//! The workbench (tabs, panes, focus) is one value, so whatever sequence of navigation, split,
//! close, drag, delete and restart operations runs, the state stays consistent. These tests drive
//! random sequences through the same public entry points the UI uses and check
//! [`State::check_invariants`] after every step.

use std::fs;

use lumen_core::dock::{DockEdge, PRIMARY_GROUP};
use lumen_core::tabs::TabKind;

use super::support::*;
use crate::types::{CenterTab, FocusArea};
use crate::*;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() as usize) % bound.max(1)
    }
}

fn any_kind(state: &State, rng: &mut Rng) -> TabKind {
    let mut kinds = vec![TabKind::Settings, TabKind::Inbox, TabKind::Terminal];
    kinds.extend(
        state
            .chats
            .sessions
            .iter()
            .map(|s| TabKind::Session(s.id.clone())),
    );
    kinds[rng.below(kinds.len())].clone()
}

fn any_group(state: &State, rng: &mut Rng) -> u32 {
    let mut groups = state.dock().leaf_groups();
    groups.push(99); // a pane that never existed
    groups[rng.below(groups.len())]
}

/// Tab keys the view would report for the current strips (what a pointer press carries).
fn tab_keys(state: &State) -> Vec<String> {
    let mut keys = Vec::new();
    for group in state.dock().leaf_groups() {
        let Some(model) = state.layout.bench.group(group) else {
            continue;
        };
        for tab in &model.tabs {
            let name = match tab {
                TabKind::Settings => "tab.settings".to_owned(),
                TabKind::Inbox => "tab.inbox".to_owned(),
                TabKind::Terminal => "tab.terminal".to_owned(),
                TabKind::Tasks => "tab.tasks".to_owned(),
                TabKind::PullRequest => "tab.pull_request".to_owned(),
                TabKind::Diff => "tab.diff".to_owned(),
                TabKind::Browser => "tab.browser".to_owned(),
                TabKind::Editor(path) => format!("tab.editor.{path}"),
                TabKind::Session(id) => format!("tab.session.{id}"),
            };
            keys.push(if group == PRIMARY_GROUP {
                name
            } else {
                format!("dock.{group}.{name}")
            });
        }
    }
    keys
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm per operation; a split would only move the table"
)]
fn apply(state: &mut State, rng: &mut Rng) -> String {
    let op = rng.below(26);
    match op {
        0 => {
            state.show_settings();
            "show_settings".into()
        }
        1 => {
            state.close_settings();
            "close_settings".into()
        }
        2 => {
            state.open_inbox();
            "open_inbox".into()
        }
        3 => {
            state.open_terminal();
            "open_terminal".into()
        }
        4 => {
            state.toggle_terminal();
            "toggle_terminal".into()
        }
        5 => {
            state.select_center_chat();
            "select_center_chat".into()
        }
        6 => {
            state.new_session();
            "new_session".into()
        }
        7 => {
            let index = rng.below(state.chats.sessions.len());
            state.select_session(index);
            format!("select_session({index})")
        }
        8 => {
            let kind = any_kind(state, rng);
            let id = match &kind {
                TabKind::Settings => SETTINGS_TAB.to_owned(),
                TabKind::Inbox => INBOX_TAB.to_owned(),
                TabKind::Terminal => "__terminal__".to_owned(),
                TabKind::Tasks => TASKS_TAB.to_owned(),
                TabKind::PullRequest => PULL_REQUEST_TAB.to_owned(),
                other => tabs::tab_id_from_kind(other),
            };
            state.close_tab(&id);
            format!("close_tab({kind:?})")
        }
        9 => {
            state.cycle_tab(1);
            "cycle_tab(1)".into()
        }
        10 => {
            state.cycle_tab(-1);
            "cycle_tab(-1)".into()
        }
        11 => {
            let kind = any_kind(state, rng);
            state.select_tab_kind(kind.clone());
            format!("select_tab_kind({kind:?})")
        }
        12 | 13 => {
            let (kind, group) = (any_kind(state, rng), any_group(state, rng));
            let edge = [
                DockEdge::Left,
                DockEdge::Right,
                DockEdge::Top,
                DockEdge::Bottom,
            ][rng.below(4)];
            state.open_tab_in_split_at(kind.clone(), group, edge);
            format!("open_tab_in_split_at({kind:?}, {group}, {edge:?})")
        }
        14 => {
            let group = any_group(state, rng);
            state.close_dock_group(group);
            format!("close_dock_group({group})")
        }
        15 => {
            let (group, kind) = (any_group(state, rng), any_kind(state, rng));
            state.close_group_tab(group, &kind);
            format!("close_group_tab({group}, {kind:?})")
        }
        16 => {
            let (kind, group) = (any_kind(state, rng), any_group(state, rng));
            state.move_tab_to_group(&kind, group);
            format!("move_tab_to_group({kind:?}, {group})")
        }
        17 => {
            state.toggle_split_terminal();
            "toggle_split_terminal".into()
        }
        18 => {
            let (group, kind) = (any_group(state, rng), any_kind(state, rng));
            state.select_group_tab(group, &kind);
            format!("select_group_tab({group}, {kind:?})")
        }
        19 | 20 => {
            // A pointer gesture: press on a tab, move somewhere, release.
            let keys = tab_keys(state);
            if keys.is_empty() {
                return "drag(no tabs)".into();
            }
            let key = keys[rng.below(keys.len())].clone();
            let (x0, y0) = (300.0 + rng.below(900) as f32, 10.0 + rng.below(40) as f32);
            let (x1, y1) = (200.0 + rng.below(1100) as f32, 10.0 + rng.below(800) as f32);
            state.handle_pointer_down(x0, y0, Some(key.clone()));
            if rng.below(2) == 0 {
                state.set_hover(Some(keys[rng.below(keys.len())].clone()));
            }
            state.handle_pointer_move(x1, y1);
            let release_key = (rng.below(2) == 0).then(|| keys[rng.below(keys.len())].clone());
            state.handle_pointer_up(x1, y1, release_key);
            format!("drag {key} ({x0},{y0}) -> ({x1},{y1})")
        }
        21 => {
            if state.chats.sessions.len() > 1 {
                let index = rng.below(state.chats.sessions.len());
                state.delete_session_at(index);
                format!("delete_session_at({index})")
            } else {
                "delete(skipped)".into()
            }
        }
        22 => {
            state.set_focus(FocusArea::Terminal);
            "set_focus(Terminal)".into()
        }
        23 => {
            let group = any_group(state, rng);
            state.set_focused_group(group);
            format!("set_focused_group({group})")
        }
        24 => {
            let group = any_group(state, rng);
            state.toggle_group_axis(group);
            format!("toggle_group_axis({group})")
        }
        _ => {
            state.fork_session_at(0);
            "fork_session_at(0)".into()
        }
    }
}

fn check(state: &State, trail: &[String]) {
    if let Err(problem) = state.check_invariants() {
        panic!("{problem}\nafter (newest last): {trail:#?}");
    }
}

fn run(seed: u64, steps: usize) {
    let (mut state, dir) = fresh_state(&format!("tab-inv-{seed}"));
    // 250 steps per seed save on almost every action; keep the invariant walk off the fsync path.
    // `drop(state)` still flushes once.
    state.store.save_debounce = Duration::from_secs(60);
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut trail: Vec<String> = Vec::new();
    for _ in 0..steps {
        let op = apply(&mut state, &mut rng);
        trail.push(op);
        if trail.len() > 10 {
            trail.remove(0);
        }
        state.tick();
        check(&state, &trail);
        // The derived centre agrees with the route, else with the tab it comes from; a
        // destination is never a tab.
        let expected = match state.tabs().active {
            _ if state.page() == Some(PageKind::Settings) => CenterTab::Settings,
            _ if state.page() == Some(PageKind::Inbox) => CenterTab::Inbox,
            _ if state.page() == Some(PageKind::Tasks) => CenterTab::Tasks,
            TabKind::Settings | TabKind::Inbox | TabKind::Tasks => {
                panic!("a destination became a tab: {trail:#?}")
            }
            TabKind::Terminal => CenterTab::Terminal,
            TabKind::PullRequest => CenterTab::PullRequest,
            TabKind::Editor(_) => CenterTab::Editor,
            TabKind::Diff => CenterTab::Diff,
            TabKind::Browser => CenterTab::Browser,
            TabKind::Session(_) => CenterTab::Chat,
        };
        assert_eq!(state.center_tab(), expected, "{trail:#?}");
    }
    state.terminal_restart();
    drop(state);
    drop(dir);
}

#[test]
fn navigation_split_close_drag_and_delete_keep_the_state_consistent() {
    for seed in 1..=2 {
        run(seed, 120);
    }
}

#[test]
fn a_restart_in_the_middle_of_any_layout_restores_a_consistent_state() {
    let (mut state, dir) = fresh_state("tab-inv-restart");
    let data = dir.join("data");
    let mut rng = Rng(0xDEAD_BEEF);
    let mut trail = Vec::new();
    for round in 0..5 {
        for _ in 0..12 {
            trail.push(apply(&mut state, &mut rng));
        }
        trail.drain(..trail.len().saturating_sub(10));
        state.flush_saves();
        let before_dock = state.dock().layout().clone();
        let before_tabs = state.tabs().tabs.clone();
        drop(state);
        state = State::new_with_data_dir(data.clone());
        state.models.provider = "missing-provider".into();
        state.models.model = "missing-model".into();
        let _ = state.tick();
        if let Err(problem) = state.check_invariants() {
            panic!("round {round}: {problem}\nafter: {trail:#?}");
        }
        // What was persisted comes back (the layout and the strip), not just something valid.
        assert_eq!(
            state.dock().layout(),
            &before_dock,
            "round {round}: {trail:#?}"
        );
        let strip: Vec<_> = state
            .tabs()
            .tabs
            .iter()
            .filter(|tab| !matches!(tab, TabKind::Terminal))
            .cloned()
            .collect();
        let want: Vec<_> = before_tabs
            .iter()
            .filter(|tab| !matches!(tab, TabKind::Terminal))
            .cloned()
            .collect();
        assert_eq!(strip, want, "round {round}: {trail:#?}");
    }
}

/// Corrupt the persisted tabs/dock/focus in every way a bad write or a hand edit could, then
/// start: the app must come up consistent, never panic and keep the sessions.
#[test]
fn corrupted_persisted_tabs_dock_and_focus_still_start_a_consistent_state() {
    let (mut state, dir) = fresh_state("tab-inv-corrupt");
    state.new_session();
    state.new_session();
    state.open_tab_in_split_at(TabKind::Settings, PRIMARY_GROUP, DockEdge::Right);
    state.flush_saves();
    let data = dir.join("data");
    let store = data.join("sessions.json");
    let original: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&store).unwrap()).unwrap();
    let session_ids: Vec<String> = state.chats.sessions.iter().map(|s| s.id.clone()).collect();
    drop(state);

    let tab = |n: usize| match n % 6 {
        0 => serde_json::json!("Settings"),
        1 => serde_json::json!("Inbox"),
        2 => serde_json::json!("Terminal"),
        3 => serde_json::json!({"Session": ""}),
        4 => serde_json::json!({"Session": "no-such-session"}),
        _ => serde_json::json!({"Session": session_ids[n % session_ids.len()]}),
    };
    let mut rng = Rng(0xBAD5_EED5);
    for round in 0..6 {
        let mut broken = original.clone();
        let tabs: Vec<_> = (0..rng.below(6)).map(|_| tab(rng.below(60))).collect();
        broken["tabs"] = serde_json::json!({"tabs": tabs, "active": tab(rng.below(60))});
        let groups: Vec<_> = (0..rng.below(4))
            .map(|n| {
                let tabs: Vec<_> = (0..rng.below(4)).map(|_| tab(rng.below(60))).collect();
                (
                    n.to_string(),
                    serde_json::json!({"tabs": tabs, "active": tab(rng.below(60))}),
                )
            })
            .collect();
        broken["dock"] = serde_json::json!({
            "layout": {"kind": "split", "id": rng.below(3), "axis": "horizontal", "ratio": rng.below(300) as f64 / 100.0 - 1.0,
                "first": {"kind": "leaf", "group": rng.below(4)},
                "second": {"kind": "leaf", "group": rng.below(4)}},
            "groups": groups.into_iter().collect::<serde_json::Map<_, _>>(),
            "next_id": rng.below(3),
        });
        broken["focus"] =
            serde_json::json!(["Terminal", "Viewer", "Files", "nonsense"][rng.below(4)]);
        broken["split_terminal"] = serde_json::json!(rng.below(2) == 0);
        fs::write(&store, serde_json::to_string(&broken).unwrap()).unwrap();
        let mut state = State::new_with_data_dir(data.clone());
        state.tick();
        if let Err(problem) = state.check_invariants() {
            panic!("round {round}: {problem}\npersisted: {broken}");
        }
        assert!(
            state.chats.sessions.len() >= 3,
            "round {round}: sessions kept"
        );
        // And it keeps working afterwards.
        state.open_inbox();
        state.select_center_chat();
        state.close_tab(&session_ids[0]);
        if let Err(problem) = state.check_invariants() {
            panic!("round {round} after use: {problem}");
        }
    }
}

#[test]
fn closing_a_split_sessions_tab_never_leaves_a_ghost_pane() {
    let (mut state, _dir) = fresh_state("tab-inv-ghost");
    state.new_session();
    let id = state.chats.sessions[state.active_index()].id.clone();
    state.open_tab_in_split_at(TabKind::Session(id.clone()), PRIMARY_GROUP, DockEdge::Right);
    state.check_invariants().unwrap();
    // Selecting that session brings it to the primary pane instead of showing it twice.
    let index = state
        .chats
        .sessions
        .iter()
        .position(|s| s.id == id)
        .unwrap();
    state.select_session(index);
    state.check_invariants().unwrap();
    let panes_with_it = state
        .dock()
        .leaf_groups()
        .into_iter()
        .filter(|group| {
            state
                .layout
                .bench
                .group(*group)
                .is_some_and(|model| model.tabs.contains(&TabKind::Session(id.clone())))
        })
        .count();
    assert_eq!(panes_with_it, 1, "the session is shown in exactly one pane");
}
