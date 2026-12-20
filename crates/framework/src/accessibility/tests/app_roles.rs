//! The app-facing roles the Lumen view emits, exercised through the real tree builder.

use super::{by_key, hit, id_by_key};
use accesskit::Role;
use lumen_ui::{AccessInfo, Live, Scene};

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
fn state_facts_map_without_false_toggles() {
    let mut rail = hit(
        Some("rail.a"),
        0.0,
        0.0,
        28.0,
        28.0,
        Some("button"),
        Some("Inbox"),
    );
    rail.press = true;
    rail.checked = Some(true);
    rail.access = Some(
        AccessInfo::default()
            .with_current(true)
            .with_menu_popup()
            .into(),
    );
    let mut toggle = hit(
        Some("wrap"),
        0.0,
        30.0,
        28.0,
        28.0,
        Some("button"),
        Some("Wrap"),
    );
    toggle.press = true;
    toggle.checked = Some(true);
    let mut row = hit(
        Some("session.1"),
        0.0,
        60.0,
        90.0,
        20.0,
        Some("listitem"),
        Some("Fix"),
    );
    row.checked = Some(true);
    let mut field = hit(
        Some("name"),
        0.0,
        90.0,
        90.0,
        20.0,
        Some("textbox"),
        Some("Name"),
    );
    field.access = Some(
        AccessInfo::default()
            .with_invalid(true)
            .with_required(true)
            .into(),
    );
    let scene = Scene::default().with_hits(vec![rail, toggle, row, field]);
    let update = super::build_tree_update(&scene, None, (400, 300), 1.0);

    assert_eq!(by_key(&update, "rail.a").toggled(), None);
    assert_eq!(
        by_key(&update, "rail.a").aria_current(),
        Some(accesskit::AriaCurrent::True)
    );
    assert_eq!(
        by_key(&update, "rail.a").has_popup(),
        Some(accesskit::HasPopup::Menu)
    );
    assert_eq!(
        by_key(&update, "wrap").toggled(),
        Some(accesskit::Toggled::True)
    );
    assert_eq!(by_key(&update, "session.1").toggled(), None);
    assert_eq!(by_key(&update, "session.1").is_selected(), Some(true));
    assert!(by_key(&update, "name").is_required());
    assert_eq!(
        by_key(&update, "name").invalid(),
        Some(accesskit::Invalid::True)
    );
}

#[test]
fn scrims_are_unnamed_and_not_clickable() {
    let mut scrim = hit(
        Some("quick.scrim"),
        0.0,
        0.0,
        400.0,
        300.0,
        Some("button"),
        Some("Close dialog"),
    );
    scrim.press = true;
    let scene = Scene::default().with_hits(vec![scrim]);
    let update = super::build_tree_update(&scene, None, (400, 300), 1.0);
    let node = by_key(&update, "quick.scrim");
    assert_ne!(node.role(), Role::Button);
    assert_eq!(node.label(), None);
    assert!(!node.supports_action(accesskit::Action::Click));
}
