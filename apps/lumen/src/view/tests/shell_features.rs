//! Round 21 shell features: pet overlay/segment, workspace PR badge and context menu, tab drag
//! preview and the blame chip's commit viewer.

use super::*;
use crate::tabs::TabKind;

fn scene_state(name: &str) -> (TempDir, State) {
    let dir = temp_dir(&format!("shell-features-{name}"));
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene(name);
    (dir, state)
}

#[test]
fn pet_is_gated_by_setting_and_dismissed_from_the_status_segment() {
    let dir = temp_dir("pet-default");
    let state = State::new_with_data_dir(dir.to_path_buf());
    let text = tree(state, 1568.0, 1005.0);
    assert!(!text.contains("key=status.pet"), "{text}");
    assert!(!text.contains("key=pet.overlay"), "{text}");

    let (_dir, state) = scene_state("pet");
    let text = tree(state, 1568.0, 1005.0);
    assert!(
        text.contains("key=status.pet"),
        "{}",
        &text[..text.len().min(4000)]
    );
    assert!(
        text.contains("key=pet.overlay"),
        "{}",
        &text[..text.len().min(4000)]
    );
    assert!(
        text.contains("Pet, running"),
        "pet reflects the running subagent"
    );

    let (_hidden_dir, mut hidden) = scene_state("pet");
    hidden.toggle_pet_visible();
    let text = tree(hidden, 1568.0, 1005.0);
    assert!(text.contains("key=status.pet"));
    assert!(text.contains("Pet hidden") || text.contains("Show pet"));
    assert!(!text.contains("key=pet.overlay"), "hidden pet overlay");
}

#[test]
fn workspace_cards_show_pr_badge_and_context_menu_actions() {
    let (_dir, state) = scene_state("workspaces");
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("#42"), "seeded PR badge missing");
    assert!(
        text.contains("PR #42 open"),
        "card accessible label names the PR"
    );
    assert!(
        !text.contains("key=ws.sleep."),
        "hover-only sleep button replaced by menu"
    );
    assert!(
        !text.contains("key=ws.archive."),
        "hover-only archive button replaced by menu"
    );

    let dir = temp_dir("ws-menu-tree");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("ws-menu");
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=context.menu.0"), "{text}");
    for label in [
        "Open",
        "Rename…",
        "Copy Path",
        "Open in Terminal",
        "Sleep Workspace",
        "Archive Workspace",
        "Remove Workspace",
    ] {
        assert!(text.contains(label), "missing menu row {label}");
    }
}

#[test]
fn blame_chip_is_a_button_and_commit_scene_opens_git_show() {
    let (_dir, state) = scene_state("blame-commit");
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=status.blame"));
    assert!(text.contains("Open commit ·"));
    assert!(text.contains("git show a1b2c3d4e5f6"));
    assert!(text.contains("Keep the sidebar width across restarts"));
}

#[test]
fn primary_tab_drag_previews_reorder_and_stays_in_its_group() {
    let (_dir, state) = scene_state("tab-drag");
    let drag = state.tab_drag();
    assert!(drag.dragging.is_some(), "primary tab drag started");
    assert_eq!(drag.drag_group, crate::dock::PRIMARY_GROUP);
    assert_eq!(drag.drop_group, crate::dock::PRIMARY_GROUP);
    assert!(drag.drop_target.is_some(), "reorder target");
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=tabs.primary"));
    assert!(text.contains("key=tab.session."));

    // A split-pane tab drag must not mark the primary strip's tab of the same kind.
    let mut state = State::new_with_data_dir(_dir.to_path_buf());
    state.split_tab(TabKind::Terminal, crate::dock::SplitAxis::Horizontal);
    let group = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != crate::dock::PRIMARY_GROUP)
        .expect("split group");
    state.handle_pointer_down(800.0, 20.0, Some(format!("dock.{group}.tab.terminal")));
    state.handle_pointer_move(900.0, 30.0);
    let drag = state.tab_drag();
    if drag.dragging == Some(&TabKind::Terminal) {
        assert_ne!(drag.drag_group, crate::dock::PRIMARY_GROUP);
    }
}
