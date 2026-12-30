//! Round 21 shell features: pet overlay/segment, workspace PR badge and context menu, tab drag
//! preview and the blame chip's commit viewer.

use super::*;
use crate::tabs::TabKind;
use lumen_framework::KeyInput;

fn scene_state(name: &str) -> (TempDir, State) {
    let dir = temp_dir(&format!("shell-features-{name}"));
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene(name);
    (dir, state)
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
fn new_tab_button_opens_the_tab_menu_and_keyboard_activates_rows() {
    let (_dir, mut state) = scene_state("workspaces");
    state.set_agent_cli_status_for_test(
        "claude",
        crate::state::AgentCliStatus::Installed {
            path: "/usr/local/bin/claude".into(),
            version: Some("2.1.0".into()),
        },
    );
    state.set_agent_cli_status_for_test(
        "codex",
        crate::state::AgentCliStatus::Installed {
            path: "/usr/local/bin/codex".into(),
            version: Some("0.42.0".into()),
        },
    );
    let before = state.sessions().len();
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    assert!(runtime.tree_text().contains("key=tab.new"));
    click(&mut runtime, "tab.new");
    let text = runtime.tree_text().to_owned();
    for label in [
        "key=newtab.menu",
        "Search, e.g. Opus 5.5",
        "Claude",
        "Codex",
        "Agent settings",
        "Recent",
        "key=newtab.create.terminal",
        "key=newtab.create.browser",
        "key=newtab.create.file",
        "key=newtab.create.chat",
    ] {
        assert!(
            text.contains(label),
            "missing new-tab content {label}: {text}"
        );
    }
    assert_eq!(runtime.state().sessions().len(), before);
    // Typing filters the rows; Enter runs the selected create action.
    for ch in "new chat".chars() {
        runtime
            .state_mut()
            .handle_key(KeyInput::Text(ch.to_string()));
    }
    runtime.frame(0.0);
    runtime.state_mut().handle_key(KeyInput::Enter);
    runtime.frame(0.0);
    assert_eq!(runtime.state().sessions().len(), before + 1);
    assert!(!runtime.state().new_tab_menu_open());
    // The submenu of an agent lists its launch variants and settings row.
    click(&mut runtime, "tab.new");
    runtime.state_mut().handle_key(KeyInput::Enter);
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("Launch Claude"), "{text}");
    assert!(
        text.contains("Claude · sonnet") || text.contains("Claude · opus"),
        "{text}"
    );
    runtime.state_mut().handle_key(KeyInput::Escape);
    runtime.frame(0.0);
    assert!(
        runtime.state().new_tab_menu_open(),
        "Escape closes the submenu first"
    );
    runtime.state_mut().handle_key(KeyInput::Escape);
    runtime.frame(0.0);
    assert!(!runtime.state().new_tab_menu_open());
    // New terminal opens the terminal tab.
    let mut runtime = runtime_for(
        State::new_with_data_dir(_dir.to_path_buf()),
        (1568.0, 1005.0),
    );
    click(&mut runtime, "tab.new");
    click(&mut runtime, "newtab.create.terminal");
    assert_eq!(runtime.state().tabs().active, TabKind::Terminal);
}

#[test]
fn sidebar_sections_collapse_and_persist_across_restarts() {
    let dir = temp_dir("sidebar-collapse");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("home");
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    let before = runtime.tree_text().to_owned();
    assert!(before.contains("key=sidebar.sessions"), "{before}");
    click(&mut runtime, "section.sessions.toggle");
    let text = runtime.tree_text().to_owned();
    assert!(!text.contains("key=sidebar.sessions"), "{text}");
    assert!(text.contains("key=section.sessions.toggle"), "{text}");
    // Reloading the same data dir keeps the section folded.
    let reopened = State::new_with_data_dir(dir.to_path_buf());
    let text = tree(reopened, 1568.0, 1005.0);
    assert!(
        !text.contains("key=sidebar.sessions"),
        "collapsed section stayed folded: {text}"
    );
}

#[test]
fn middle_click_closes_primary_and_dock_tabs() {
    use crate::tabs::TabKind;
    let dir = temp_dir("middle-close");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    state.new_session();
    let first = state
        .tabs()
        .tabs
        .iter()
        .find_map(|kind| match kind {
            TabKind::Session(id) => Some(id.clone()),
            _ => None,
        })
        .expect("session tab");
    assert!(state.handle_middle_click(Some(&format!("tab.session.{first}"))));
    assert!(
        !state
            .tabs()
            .tabs
            .iter()
            .any(|kind| kind == &TabKind::Session(first.clone()))
    );
    // Close buttons and pane controls are not tab keys.
    assert!(!state.handle_middle_click(Some(&format!("tab.close.{first}"))));
    // Dock tab: split a terminal pane and middle-click its tab.
    state.split_tab(TabKind::Terminal, crate::dock::SplitAxis::Horizontal);
    let group = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != crate::dock::PRIMARY_GROUP)
        .expect("split group");
    assert!(state.handle_middle_click(Some(&format!("dock.{group}.tab.terminal"))));
    assert!(
        state
            .dock()
            .group(group)
            .is_none_or(|model| !model.tabs.contains(&TabKind::Terminal)),
        "dock terminal tab closed"
    );
}

#[test]
fn workspace_cards_drag_to_reorder_and_switch_to_manual_sort() {
    let (_dir, mut state) = scene_state("workspaces");
    state.set_workspace_view(crate::state::ViewFilter::Active);
    let rows: Vec<String> = state
        .workspace_list_view()
        .groups
        .iter()
        .flat_map(|group| group.rows.iter().map(|row| row.path.clone()))
        .collect();
    assert!(rows.len() >= 3, "seeded workspaces");
    let from = rows[0].clone();
    let target = rows[2].clone();
    state.handle_pointer_down(120.0, 300.0, Some("ws.open.0".into()));
    state.handle_pointer_move(120.0, 330.0);
    state.set_hover(Some("ws.open.2".into()));
    state.handle_pointer_move(140.0, 360.0);
    let (dragged, over) = state.workspace_drag_paths();
    assert_eq!(dragged, Some(from.as_str()));
    assert_eq!(over, Some(target.as_str()));
    state.handle_pointer_up(140.0, 360.0, Some("ws.open.2".into()));
    let view = state.workspace_list_view();
    assert_eq!(view.sort, crate::state::SortBy::Manual);
    let order: Vec<String> = view
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.path)
        .collect();
    assert_eq!(
        order[1], from,
        "dragged card sits before its target: {order:?}"
    );
}

#[test]
fn empty_accounts_panel_says_there_are_no_accounts() {
    let dir = temp_dir("shell-features-no-accounts");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.toggle_accounts_panel();
    assert!(state.accounts_view().is_empty());
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains(&crate::view::i18n::tr("shell.popovers.no_accounts")));
    assert!(!text.contains(&crate::view::i18n::tr("shell.popovers.no_ports")));
}

#[test]
fn one_visible_button_per_action_in_the_shell() {
    let (_dir, state) = scene_state("workspaces");
    let text = tree(state, 1568.0, 1005.0);
    // The open inspector's own strip closes it.
    assert!(text.contains("key=inspector.close"));
    assert!(!text.contains("key=inspector.header.toggle"));
    // The rail's avatar opens the accounts.
    assert!(text.contains("key=rail.profile"));
    assert!(!text.contains("key=status.accounts"));

    // An empty project list offers one way to add, on the row that says it is empty.
    let dir = temp_dir("shell-features-no-projects");
    let text = tree(State::new_with_data_dir(dir.to_path_buf()), 1512.0, 948.0);
    assert!(text.contains("key=workspaces.empty.add_project"));
    assert!(!text.contains("key=workspaces.new "));
}
