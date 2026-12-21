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
