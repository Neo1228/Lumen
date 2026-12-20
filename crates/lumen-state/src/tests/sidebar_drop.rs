//! OS folder and file drops: sidebar adds a project, other surfaces keep open/attach.

use std::fs;

use super::support::*;
use crate::*;

fn sidebar_point(state: &State) -> (f32, f32) {
    let widths = state.layout_widths();
    assert!(widths.sidebar > 0.0, "sidebar is open in this test");
    (widths.rail + widths.sidebar * 0.5, 200.0)
}

#[test]
fn dropping_a_folder_on_the_sidebar_opens_the_add_project_dialog_prefilled() {
    let (mut state, dir) = fresh_state("sidebar-drop-folder");
    let dropped = dir.join("dropped-project");
    fs::create_dir_all(&dropped).unwrap();
    let (x, y) = sidebar_point(&state);

    state.os_file_hover(Some(dropped.clone()), x, y);
    assert!(
        state.sidebar_drop_hover(),
        "hover over the sidebar shows the overlay"
    );

    state.os_file_dropped(dropped.clone(), x, y);
    assert!(!state.sidebar_drop_hover(), "drop clears the overlay");
    let view = state.add_repo_view().expect("Add Project dialog opens");
    assert_eq!(view.step, AddRepoStep::Open);
    assert_eq!(view.focus, AddRepoField::Path);
    assert_eq!(view.path.text(), dropped.to_string_lossy());
    assert!(view.error.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hovering_elsewhere_or_without_a_path_never_shows_the_overlay() {
    let (mut state, dir) = fresh_state("sidebar-drop-hover");
    let dropped = dir.join("elsewhere");
    fs::create_dir_all(&dropped).unwrap();
    let (x, y) = sidebar_point(&state);
    state.os_file_hover(None, x, y);
    assert!(!state.sidebar_drop_hover());
    let widths = state.layout_widths();
    state.os_file_hover(
        Some(dropped.clone()),
        widths.rail + widths.sidebar + 80.0,
        y,
    );
    assert!(!state.sidebar_drop_hover(), "pointer outside the sidebar");
    state.toggle_sidebar();
    state.os_file_hover(Some(dropped), x, y);
    assert!(
        !state.sidebar_drop_hover(),
        "closed sidebar has no drop target"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dropping_a_file_on_the_sidebar_points_at_folders_and_opens_nothing() {
    let (mut state, dir) = fresh_state("sidebar-drop-file");
    let file = dir.join("workspace/notes.txt");
    fs::write(&file, "hello").unwrap();
    let (x, y) = sidebar_point(&state);
    state.os_file_dropped(file, x, y);
    assert!(state.add_repo_view().is_none());
    assert_eq!(state.status, "Drop a folder to add it as a project.");
    assert!(state.draft.is_empty(), "chat stays untouched");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dropping_a_file_away_from_the_sidebar_still_attaches_it_to_the_chat() {
    let (mut state, dir) = fresh_state("sidebar-drop-chat");
    let file = dir.join("workspace/handler.rs");
    fs::write(&file, "fn h() {}\n").unwrap();
    let widths = state.layout_widths();
    let x = widths.rail + widths.sidebar + 60.0;
    state.os_file_dropped(file, x, 200.0);
    assert!(state.add_repo_view().is_none());
    assert!(
        state.draft.contains("@handler.rs"),
        "chat attachment: {}",
        state.draft
    );
    assert!(!state.sidebar_drop_hover());
    let _ = fs::remove_dir_all(&dir);
}
