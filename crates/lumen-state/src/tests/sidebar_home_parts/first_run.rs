//! Fresh home, the first-run checklist and the dashboard lane menu.

use std::time::{Duration, Instant};

use super::super::support::*;
use crate::workspaces::SetupMilestone;
use crate::{DashboardLane, State};

fn poll_until_listed(state: &mut State) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while state.workspace_list_view().groups.is_empty() && Instant::now() < deadline {
        state.poll_nav();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_launch_folder_becomes_a_project_without_git() {
    let (mut state, dir) = fresh_state("launch-folder");
    let folder = dir.join("notes");
    std::fs::create_dir_all(&folder).expect("folder");
    // A broken gitfile keeps git from answering for a checkout above the temp directory.
    std::fs::write(folder.join(".git"), "not a gitfile").expect("gitfile");
    state.set_workspace(&folder);
    assert_eq!(state.launch_folder_name().as_deref(), Some("notes"));
    state.open_launch_folder();
    state.enable_nav_scans();
    poll_until_listed(&mut state);
    let groups = state.workspace_list_view().groups;
    assert_eq!(
        groups.first().map(|group| group.name.as_str()),
        Some("notes")
    );
}

#[test]
fn a_seen_marker_alone_ticks_no_checklist_step() {
    // The nine-step flow wrote the same marker when it was skipped on its first screen.
    let (_, dir) = fresh_state("checklist-migration");
    let data = dir.join("migrated");
    std::fs::create_dir_all(&data).expect("data dir");
    std::fs::write(data.join("onboarding.json"), "{\"seen\":true}").expect("marker");
    std::fs::write(data.join("setup-guide.json"), "{\"done\":[\"browser\"]}").expect("guide");
    let mut state = State::new_with_data_dir(data);
    state.open_setup_guide();
    let view = state.setup_guide_view().expect("guide open");
    let done: Vec<SetupMilestone> = view
        .steps
        .iter()
        .filter(|step| step.done)
        .map(|step| step.milestone)
        .collect();
    assert!(done.contains(&SetupMilestone::Browser), "{done:?}");
    for milestone in [SetupMilestone::Appearance, SetupMilestone::AgentSurface] {
        assert!(!done.contains(&milestone), "{milestone:?} in {done:?}");
    }
}

#[test]
fn the_lane_menu_moves_a_card_and_resets_it() {
    let (mut state, _dir) = fresh_state("lane-menu");
    state.scene_workspaces();
    state.open_dashboard_page();
    let card = state
        .dashboard_cards()
        .into_iter()
        .find(|card| !card.archived && card.lane != DashboardLane::Done)
        .expect("movable card");
    let key = format!("dashboard.lanes.{}", card.path);
    let run = |state: &mut State, label: &str| {
        let rows = state.context_menu_entries(&key);
        let row = rows.into_iter().find(|row| row.label == label);
        state.run_menu_action(row.expect("menu row").action);
    };
    run(&mut state, "Done");
    let lane = |state: &State| {
        let cards = state.dashboard_cards();
        cards
            .into_iter()
            .find(|other| other.path == card.path)
            .map(|other| other.lane)
    };
    assert_eq!(lane(&state), Some(DashboardLane::Done));
    run(&mut state, "Reset");
    assert_eq!(lane(&state), Some(card.lane));
}
