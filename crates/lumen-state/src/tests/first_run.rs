//! Fresh home, the first-run checklist and the dashboard lane menu.

use super::support::*;
use crate::workspaces::SetupMilestone;
use crate::{DashboardLane, State};

fn poll_until_listed(state: &mut State) {
    lumen_common::testutil::wait_for("the workspace list", || {
        state.poll_nav();
        !state.workspace_list_view().groups.is_empty()
    });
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

/// Every file below `dir` with its content.
fn files_of(dir: &std::path::Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut files = std::collections::BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                files.insert(path.clone(), std::fs::read(&path).expect("file"));
            }
        }
    }
    files
}

/// The folders an earlier program used are nobody's: Lumen starts empty beside them, writes to its
/// own and leaves them as they are.
#[test]
fn folders_of_an_earlier_program_are_left_alone() {
    let (_, dir) = fresh_state("earlier-folders");
    let (home, work) = (dir.join("home"), dir.join("work"));
    for old in [home.join(".hearth"), work.join(".hearth")] {
        for (name, text) in [
            (
                "lumen/sessions.json",
                r#"{"version":3,"sessions":[{"id":"old-1","title":"Old chat"}]}"#,
            ),
            ("lumen/preferences.json", r#"{"theme":"light"}"#),
            ("hooks.json", r#"{"on_pre_tool_use":["exit 2"]}"#),
            ("mcp.json", r#"{"servers":{"old":{"command":"old"}}}"#),
            (
                "plugins/old/lumen-plugin.json",
                r#"{"name":"Old","version":"1"}"#,
            ),
        ] {
            let file = old.join(name);
            std::fs::create_dir_all(file.parent().expect("parent")).expect("old folder");
            std::fs::write(file, text).expect("old file");
        }
    }
    let before = (files_of(&home), files_of(&work));
    for macos in [true, false] {
        let data = lumen_provider::lumen_data_dir_for(&lumen_provider::DataDirEnv {
            home: Some(home.clone()),
            macos,
            ..lumen_provider::DataDirEnv::default()
        });
        assert!(!data.exists());
        let mut state = State::new_with_data_dir(data.clone());
        state.set_workspace(&work);
        settle(&mut state);
        assert!(state.sessions().iter().all(|chat| chat.messages.is_empty()));
        assert!(state.sessions().iter().all(|chat| chat.title != "Old chat"));
        state.refresh_plugins();
        assert!(state.ext.plugins.is_empty());
        let gates = lumen_workspace::tool_pipeline::GateSet::load(&data, &work, &[]);
        assert!(gates.is_empty(), "nothing old refuses a call");
        state.push_inbox("Kept", "", "job", "");
        state.save();
        settle(&mut state);
        drop(state);
        assert!(data.join("sessions.json").is_file());
        std::fs::remove_dir_all(&data).expect("only the new folder was written");
    }
    let old = |files: std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>| {
        let kept = files.into_iter();
        kept.filter(|(path, _)| path.components().any(|part| part.as_os_str() == ".hearth"))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    assert_eq!((old(files_of(&home)), old(files_of(&work))), before);
}
