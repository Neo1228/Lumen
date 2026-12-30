//! SidebarHome: this owner's view tests. Declare test modules here (`mod name;` is
//! `sidebar_home_parts/name.rs`); only the SidebarHome owner edits this file.

use super::*;

const WIDE: (f32, f32) = (1512.0, 948.0);

fn keys(runtime: &Runtime<State>, prefix: &str) -> Vec<String> {
    runtime
        .tree_text()
        .split_whitespace()
        .filter_map(|token| token.strip_prefix("key="))
        .filter(|key| key.starts_with(prefix))
        .map(str::to_owned)
        .collect()
}

#[test]
fn fresh_home_offers_the_launch_folder_and_no_workspace_actions() {
    let dir = temp_dir("fresh-home");
    let folder = dir.join("notes");
    std::fs::create_dir_all(&folder).expect("folder");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&folder);
    let runtime = runtime_for(state, WIDE);
    assert_eq!(
        keys(&runtime, "home.landing.")
            .iter()
            .filter(|key| {
                key.ends_with("open_folder")
                    || key.ends_with("add_project")
                    || key.ends_with("create_workspace")
            })
            .count(),
        2
    );
    assert!(first_key(&runtime, "home.landing.open_folder").is_some());
    assert!(first_key(&runtime, "sidebar.bots.empty").is_none());
}

fn scene(name: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.join("data"));
    assert!(state.apply_scene(name), "unknown scene {name}");
    state.handle_resize(WIDE.0, WIDE.1);
    (dir, runtime_for(state, WIDE))
}

#[test]
fn the_sessions_tab_scrolls_past_what_fits() {
    let (_dir, mut runtime) = scene("inspector-sessions");
    let last = "inspector.session.claude.session-23";
    assert!(keys(&runtime, last).is_empty());
    let first = keys(&runtime, "inspector.session.");
    assert!(first.len() > 3 && first.len() < 24, "{first:?}");
    let x = WIDE.0 - 100.0;
    runtime.state_mut().handle_scroll_at(x, 300.0, -10_000.0);
    runtime.mark_dirty();
    runtime.frame(0.0);
    assert_eq!(keys(&runtime, last).len(), 1);
    assert!(keys(&runtime, "inspector.session.claude.session-0 ").is_empty());
    // Home on a focused row brings the newest session back.
    runtime.state_mut().on_focus_key(Some(last));
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Home);
    runtime.mark_dirty();
    runtime.frame(0.0);
    assert_eq!(
        keys(&runtime, "inspector.session.claude.session-0").len(),
        1
    );
}

#[test]
fn an_editable_diff_in_a_split_pane_has_target_high_rows() {
    let (_dir, runtime) = scene("split-chat-editable-diff");
    let row = first_key(&runtime, "scm.diff.row.").expect("diff rows");
    let (.., h) = tree_rect(runtime.tree_text(), &format!("key={row} "));
    assert!((h - 24.0).abs() < 0.5, "row height {h}");
}

#[test]
fn a_plain_folder_offers_no_source_control_or_checks_tab() {
    let dir = temp_dir("plain-tabs");
    let folder = dir.join("notes");
    std::fs::create_dir_all(&folder).expect("folder");
    // The scratch folder itself may sit inside a checkout.
    if folder.ancestors().any(|at| at.join(".git").exists()) {
        return;
    }
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&folder);
    state.set_inspector_tab(crate::state::InspectorTab::Files);
    state.handle_resize(WIDE.0, WIDE.1);
    let runtime = runtime_for(state, WIDE);
    assert!(first_key(&runtime, "inspector.tab.files").is_some());
    assert!(first_key(&runtime, "inspector.tab.source-control").is_none());
    assert!(first_key(&runtime, "inspector.tab.checks").is_none());
}

#[test]
fn a_narrow_sidebar_moves_the_tabs_that_do_not_fit_into_a_menu() {
    // The scene draws the inspector as narrow as its edge drags.
    let (_dir, mut runtime) = scene("inspector-tabs-narrow");
    assert!(runtime.state().layout_widths().inspector < 230.0);
    let shown = keys(&runtime, "inspector.tab.");
    assert!(
        shown.iter().any(|key| key == "inspector.tab.more"),
        "{shown:?}"
    );
    // The showing tab keeps its place in the bar.
    assert!(
        shown.iter().any(|key| key == "inspector.tab.agents"),
        "{shown:?}"
    );
    let (x, _, w, _) = tree_rect(runtime.tree_text(), "key=inspector.tab.more ");
    assert!(x + w <= WIDE.0, "the button is outside the window");
    click(&mut runtime, "inspector.tab.more");
    let tree = runtime.tree_text().to_owned();
    for label in ["Search", "Notes"] {
        assert!(tree.contains(label), "{label} is unreachable");
    }
}

#[test]
fn a_dashboard_card_has_one_press_target_per_destination() {
    let mut state = State::new_with_data_dir(temp_dir("dashboard-targets").join("data"));
    state.apply_scene("dashboard");
    let mut runtime = runtime_for(state, WIDE);
    assert!(first_key(&runtime, "dashboard.card.body.").is_some());
    assert!(keys(&runtime, "dashboard.open.").is_empty());
    assert!(
        keys(&runtime, "dashboard.agent.open.").len() <= keys(&runtime, "dashboard.agent.").len()
    );
    // Open and every lane move sit in the card's ⋯ menu.
    let button = first_key(&runtime, "dashboard.more.").expect("card menu button");
    click(&mut runtime, &button);
    assert!(runtime.state().input().context_menu.is_some());
    let tree = runtime.tree_text();
    assert!(
        tree.contains("Needs you") && tree.contains("Idle"),
        "{tree}"
    );
}
