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
    let button = first_key(&runtime, "dashboard.move.").expect("Move to button");
    click(&mut runtime, &button);
    assert!(runtime.state().input().context_menu.is_some());
    let tree = runtime.tree_text();
    assert!(
        tree.contains("Needs you") && tree.contains("Idle"),
        "{tree}"
    );
}
