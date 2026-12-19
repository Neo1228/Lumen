//! The app-facing roles the Lumen view emits, exercised through the real tree builder.

use super::{by_key, hit, id_by_key};
use accesskit::{NodeId, Role};
use lumen_ui::{AccessInfo, Live, Scene};

fn parent_of(update: &accesskit::TreeUpdate, key: &str) -> NodeId {
    let id = id_by_key(update, key);
    update
        .nodes
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.children().contains(&id))
        .map(|_| {
            update
                .nodes
                .iter()
                .find(|(_, node)| node.children().contains(&id))
                .map(|(id, _)| *id)
                .unwrap_or(NodeId(0))
        })
        .unwrap_or(NodeId(0))
}

fn roles_scene() -> Scene {
    let menu = hit(
        Some("menu"),
        0.0,
        0.0,
        200.0,
        100.0,
        Some("menu"),
        Some("Menu"),
    );
    let mut item = hit(
        Some("menu.item.0"),
        0.0,
        0.0,
        200.0,
        26.0,
        Some("menuitem"),
        Some("Rename"),
    );
    item.parent = Some(0);
    let mut disabled = hit(
        Some("menu.item.1"),
        0.0,
        26.0,
        200.0,
        26.0,
        Some("menuitem"),
        Some("Delete"),
    );
    disabled.parent = Some(0);
    disabled.access = Some(AccessInfo::default().with_disabled(true).into());

    let tabs = hit(
        Some("tabs"),
        0.0,
        0.0,
        300.0,
        26.0,
        Some("tablist"),
        Some("Sessions"),
    );
    let mut tab = hit(
        Some("tab.0"),
        0.0,
        0.0,
        100.0,
        26.0,
        Some("tab"),
        Some("One"),
    );
    tab.parent = Some(1);
    tab.checked = Some(true);

    let list = hit(
        Some("list"),
        0.0,
        0.0,
        200.0,
        40.0,
        Some("list"),
        Some("Sessions"),
    );
    let mut row = hit(
        Some("row.0"),
        0.0,
        0.0,
        200.0,
        20.0,
        Some("listitem"),
        Some("First"),
    );
    row.parent = Some(2);

    let heading = hit(
        Some("heading"),
        0.0,
        0.0,
        200.0,
        20.0,
        Some("heading"),
        Some("Settings"),
    );
    let mut heading = heading;
    heading.access = Some(AccessInfo::default().with_heading_level(2).into());
    let mut status = hit(
        Some("status"),
        0.0,
        0.0,
        200.0,
        20.0,
        Some("status"),
        Some("Thinking"),
    );
    status.access = Some(AccessInfo::default().with_live(Live::Polite).into());

    let mut picker = hit(
        Some("picker"),
        0.0,
        0.0,
        200.0,
        100.0,
        Some("listbox"),
        Some("Go to file, 2 results"),
    );
    picker.access = Some(AccessInfo::default().with_live(Live::Polite).into());
    let mut option = hit(
        Some("quick.0"),
        0.0,
        0.0,
        200.0,
        20.0,
        Some("option"),
        Some("src/main.rs"),
    );
    option.parent = Some(7);
    option.checked = Some(true);

    let mut all = vec![
        menu, item, disabled, tabs, tab, list, row, heading, status, picker, option,
    ];
    // Parent indices refer to the final vector.
    all[1].parent = Some(0);
    all[2].parent = Some(0);
    all[4].parent = Some(3);
    all[6].parent = Some(5);
    all[10].parent = Some(9);
    Scene::default().with_hits(all)
}

#[test]
fn app_roles_are_exposed_with_their_children() {
    let scene = roles_scene();
    let update = super::build_tree_update(&scene, Some("tab.0"), (400, 300), 1.0);

    assert_eq!(by_key(&update, "menu").role(), Role::Menu);
    assert_eq!(by_key(&update, "menu.item.0").role(), Role::MenuItem);
    assert!(by_key(&update, "menu.item.1").is_disabled());
    assert_eq!(by_key(&update, "tabs").role(), Role::TabList);
    assert_eq!(by_key(&update, "tab.0").role(), Role::Tab);
    assert_eq!(by_key(&update, "tab.0").is_selected(), Some(true));
    assert_eq!(update.focus, id_by_key(&update, "tab.0"));
    assert_eq!(by_key(&update, "list").role(), Role::List);
    assert_eq!(by_key(&update, "row.0").role(), Role::ListItem);
    assert_eq!(by_key(&update, "heading").role(), Role::Heading);
    assert_eq!(by_key(&update, "heading").level(), Some(2));
    assert_eq!(by_key(&update, "status").role(), Role::Status);
    assert_eq!(
        by_key(&update, "status").live(),
        Some(accesskit::Live::Polite)
    );
    assert_eq!(by_key(&update, "picker").role(), Role::ListBox);
    assert_eq!(by_key(&update, "quick.0").role(), Role::ListBoxOption);
    assert_eq!(by_key(&update, "quick.0").is_selected(), Some(true));
}

#[test]
fn app_role_parents_are_the_containers_that_own_them() {
    let scene = roles_scene();
    let update = super::build_tree_update(&scene, Some("tab.0"), (400, 300), 1.0);

    assert_eq!(
        parent_of(&update, "menu.item.0"),
        id_by_key(&update, "menu")
    );
    assert_eq!(parent_of(&update, "tab.0"), id_by_key(&update, "tabs"));
    assert_eq!(parent_of(&update, "row.0"), id_by_key(&update, "list"));
    assert_eq!(parent_of(&update, "quick.0"), id_by_key(&update, "picker"));
}

#[test]
fn text_value_selection_and_live_region_are_exposed() {
    let mut composer = hit(
        Some("composer"),
        0.0,
        0.0,
        400.0,
        40.0,
        Some("multiline"),
        Some("Message composer"),
    );
    composer.focusable = true;
    composer.access = Some(
        AccessInfo::default()
            .with_value("hello 안녕")
            .with_selection(0, "hello ".len())
            .with_multiline(true)
            .with_description("Ask anything")
            .into(),
    );
    let scene = Scene::default().with_hits(vec![composer]);
    let update = super::build_tree_update(&scene, Some("composer"), (500, 200), 1.0);
    let composer_node = by_key(&update, "composer");
    let node = composer_node;
    assert_eq!(node.role(), Role::MultilineTextInput);
    assert_eq!(node.value(), Some("hello 안녕"));
    assert_eq!(node.description(), Some("Ask anything"));
    // The app owns this text: values can be typed in, an exact selection cannot be placed.
    assert!(node.supports_action(accesskit::Action::SetValue));
    assert!(node.supports_action(accesskit::Action::ReplaceSelectedText));
    assert!(!node.supports_action(accesskit::Action::SetTextSelection));
    assert!(node.supports_action(accesskit::Action::Focus));
    let run = node
        .children()
        .first()
        .copied()
        .map(|id| super::node(&update, id));
    assert_eq!(run.map(|run| run.role()), Some(Role::TextRun));
    let selection = node.text_selection().expect("selection");
    assert_eq!(selection.anchor.character_index, 0);
    assert_eq!(selection.focus.character_index, 6);
    assert_eq!(update.focus, id_by_key(&update, "composer"));
}
