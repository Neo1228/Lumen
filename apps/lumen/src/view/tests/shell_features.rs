//! Round 21 shell features: pet overlay/segment, workspace PR badge and context menu, tab drag
//! preview and the blame chip's commit viewer.

use super::*;
use crate::tabs::TabKind;
use lumen_framework::KeyInput;

/// Drag the left seam to its 220px minimum.
fn narrow_sidebar(state: &mut State, height: f32) {
    let seam = state.layout_widths().rail + state.layout_widths().sidebar;
    state.handle_pointer_down(seam, height * 0.25, None);
    state.handle_pointer_move(
        lumen_core::layout::RAIL_W + lumen_core::layout::LEFT_SIDEBAR_MIN,
        height * 0.25,
    );
    state.handle_pointer_up(
        lumen_core::layout::RAIL_W + lumen_core::layout::LEFT_SIDEBAR_MIN,
        height * 0.25,
        None,
    );
}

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

#[test]
fn sidebar_search_hint_appears_on_hover_and_wording_scopes_both_lists() {
    let dir = temp_dir("search-hint");
    let state = State::new_with_data_dir(dir.to_path_buf());
    let shortcut = state.shortcut_label("sidebar.search.toggle");
    assert!(!shortcut.is_empty(), "search shortcut bound");
    let text = tree(state, 1568.0, 1005.0);
    assert!(
        text.contains("key=nav.search role=button label=\"Search\""),
        "{text}"
    );
    assert!(!text.contains(&format!("Text \"{shortcut}\"")), "{text}");

    let mut hovered = State::new_with_data_dir(dir.to_path_buf());
    hovered.set_hover(Some("nav.search".into()));
    let text = tree(hovered, 1568.0, 1005.0);
    assert!(
        text.contains(&format!("Text \"{shortcut}\"")),
        "hover shows the search keycap: {text}"
    );
}

#[test]
fn empty_workspace_and_session_searches_offer_a_clear_action() {
    let dir = temp_dir("sidebar-clear");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("workspaces");
    state.start_search();
    state.handle_key(KeyInput::Text("zzzz-no-match".into()));
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=workspaces.empty"), "{text}");
    assert!(text.contains("key=workspaces.clear_search"), "{text}");
    assert!(text.contains("key=sessions.clear_search"), "{text}");
    click(&mut runtime, "workspaces.clear_search");
    assert_eq!(runtime.state().input().search, "");
    let text = runtime.tree_text().to_owned();
    assert!(!text.contains("key=workspaces.empty"), "{text}");
    assert!(text.contains("key=ws.open."), "{text}");
}

#[test]
fn archived_empty_state_offers_new_workspace() {
    let dir = temp_dir("workspaces-archived-empty");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("workspaces");
    state.set_workspace_view(crate::state::ViewFilter::Archived);
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("No archived workspaces"), "{text}");
    assert!(text.contains("key=workspaces.empty.new"), "{text}");
    click(&mut runtime, "workspaces.empty.new");
    assert!(runtime.state().new_workspace_view().is_some());
}

#[test]
fn narrow_sidebar_hides_secondary_badges_before_clipping_primary_text() {
    let dir = temp_dir("sidebar-narrow-fit");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_resize(900.0, 1005.0);
    state.apply_scene("workspaces");
    narrow_sidebar(&mut state, 640.0);
    let view = state.workspace_list_view();
    let feature_index = view
        .groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .position(|row| row.name.contains("feature-login"))
        .expect("seeded feature worktree");
    let feature_branch = view
        .groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .nth(feature_index)
        .map(|row| row.branch.clone())
        .unwrap_or_default();
    let text = tree(state, 900.0, 1005.0);
    assert!(
        text.contains("key=workspaces.new"),
        "primary action stays: {text}"
    );
    assert!(
        !text.contains("key=workspaces.cleanup"),
        "secondary action hides: {text}"
    );
    assert!(
        text.contains("#42"),
        "PR badge stays before git facts: {text}"
    );
    assert!(
        !text.contains("●3"),
        "dirty count yields to the PR badge: {text}"
    );
    assert!(
        !text.contains("↑2"),
        "ahead count hides when space is short: {text}"
    );

    let mut hovered = State::new_with_data_dir(dir.to_path_buf());
    hovered.handle_resize(900.0, 1005.0);
    hovered.apply_scene("workspaces");
    narrow_sidebar(&mut hovered, 640.0);
    hovered.set_hover(Some(format!("ws.open.{feature_index}")));
    hovered.prime_tooltip();
    *hovered.raw().pointer = (100.0, 300.0);
    let text = tree(hovered, 900.0, 1005.0);
    assert!(
        text.contains("key=tooltip"),
        "truncated card has a tooltip: {text}"
    );
    assert!(
        text.contains(&feature_branch),
        "tooltip names the full branch: {text}"
    );
}
