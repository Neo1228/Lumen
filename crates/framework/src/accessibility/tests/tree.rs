use super::{build_tree_update, by_key, exposed_keys, hit, id_by_key, node};
use accesskit::{Action, NodeId, Rect, Role, Toggled, TreeId};
use lumen_ui::Scene;

#[test]
fn builds_root_and_maps_roles_actions_bounds_focus() {
    let mut button = hit(
        Some("open"),
        10.0,
        20.0,
        80.0,
        30.0,
        Some("button"),
        Some("Open"),
    );
    button.press = true;
    button.focusable = true;

    let mut tab = hit(
        Some("tab.settings"),
        0.0,
        0.0,
        100.0,
        24.0,
        Some("tab"),
        None,
    );
    tab.press = true;
    tab.checked = Some(true);

    let mut switch = hit(
        Some("toggle.lights"),
        4.0,
        60.0,
        40.0,
        20.0,
        Some("switch"),
        None,
    );
    switch.focusable = true;
    switch.checked = Some(false);

    let scene = Scene::default().with_hits(vec![button, tab, switch]);
    let update = build_tree_update(&scene, Some("toggle.lights"), (400, 300), 2.0);

    // A root and three elements; the lone tab is wrapped in a tab list.
    assert_eq!(
        exposed_keys(&update),
        ["open", "tab.settings", "toggle.lights"]
    );

    let root = node(&update, NodeId(0));
    assert_eq!(root.role(), Role::Window);
    let root_bounds = root.bounds().unwrap_or_default();
    assert_eq!(
        root_bounds,
        Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 400.0,
            y1: 300.0
        }
    );
    assert_eq!(root.children().len(), 3);
    assert_eq!(root.children()[0], id_by_key(&update, "open"));
    assert_eq!(root.children()[2], id_by_key(&update, "toggle.lights"));
    assert_eq!(node(&update, root.children()[1]).role(), Role::TabList);

    let info = update.tree.as_ref().expect("tree info");
    assert_eq!(info.root, NodeId(0));
    assert_eq!(info.toolkit_name.as_deref(), Some("Lumen"));
    assert_eq!(update.tree_id, TreeId::ROOT);
    assert_eq!(update.focus, id_by_key(&update, "toggle.lights"));

    let open = by_key(&update, "open");
    assert_eq!(open.role(), Role::Button);
    assert_eq!(open.label(), Some("Open"));
    assert_eq!(open.author_id(), Some("open"));
    assert!(open.supports_action(Action::Click));
    assert!(open.supports_action(Action::Focus));
    let bounds = open.bounds().unwrap_or_default();
    assert_eq!(
        bounds,
        Rect {
            x0: 20.0,
            y0: 40.0,
            x1: 180.0,
            y1: 100.0
        }
    );

    let settings = by_key(&update, "tab.settings");
    assert_eq!(settings.role(), Role::Tab);
    assert_eq!(settings.label(), Some("Settings"));
    assert_eq!(settings.is_selected(), Some(true));
    assert_eq!(settings.toggled(), None);

    let lights = by_key(&update, "toggle.lights");
    assert_eq!(lights.role(), Role::Switch);
    assert_eq!(lights.label(), Some("Lights"));
    assert!(!lights.supports_action(Action::Click));
    assert!(lights.supports_action(Action::Focus));
    assert_eq!(lights.toggled(), Some(Toggled::False));
}

#[test]
fn skips_missing_empty_and_duplicate_keys() {
    let mut first = hit(
        Some("dup"),
        0.0,
        0.0,
        10.0,
        10.0,
        Some("button"),
        Some("First"),
    );
    first.press = true;
    let scene = Scene::default().with_hits(vec![
        hit(None, 0.0, 0.0, 10.0, 10.0, Some("label"), None),
        hit(Some(""), 0.0, 0.0, 10.0, 10.0, Some("label"), None),
        first,
        hit(
            Some("dup"),
            2.0,
            2.0,
            10.0,
            10.0,
            Some("button"),
            Some("Second"),
        ),
        hit(Some("plain"), 5.0, 5.0, 10.0, 10.0, Some("group"), None),
    ]);
    let update = build_tree_update(&scene, Some("missing"), (100, 100), 1.0);
    assert_eq!(exposed_keys(&update), ["dup", "plain"]);
    assert_eq!(update.nodes.len(), 3);
    assert_eq!(update.focus, NodeId(0));
    let dup = by_key(&update, "dup");
    assert_eq!(dup.label(), Some("First"));
    let plain = by_key(&update, "plain");
    assert_eq!(plain.role(), Role::Group);
    assert_eq!(plain.label(), Some("Plain"));
    assert!(!plain.supports_action(Action::Click));
    assert!(!plain.supports_action(Action::Focus));
}

/// Defect 14: transcript line hit areas (`msg.hit.*`) and drag regions are
/// input plumbing; they must not surface as buttons named after keys.

#[test]
fn active_overlay_layer_hides_background_nodes_from_accessibility() {
    let mut base = hit(
        Some("base.button"),
        0.0,
        0.0,
        40.0,
        20.0,
        Some("button"),
        Some("Base"),
    );
    base.press = true;
    let mut modal = hit(
        Some("modal.ok"),
        20.0,
        20.0,
        40.0,
        20.0,
        Some("button"),
        Some("OK"),
    );
    modal.press = true;
    modal.focusable = true;
    modal.layer = 1;
    let mut tooltip = hit(
        Some("tooltip"),
        0.0,
        0.0,
        10.0,
        10.0,
        Some("tooltip"),
        Some("Hint"),
    );
    tooltip.layer = 2;
    let scene = Scene::default().with_hits(vec![base, modal, tooltip]);
    let update = build_tree_update(&scene, None, (200, 100), 1.0);
    assert_eq!(exposed_keys(&update), ["modal.ok", "tooltip"]);
}
