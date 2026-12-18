use super::{build_tree_update, by_key, exposed_keys, hit, id_by_key, node};
use accesskit::{Action, NodeId, Orientation, Rect, Role, Toggled, TreeId};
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
fn checked_maps_to_selected_for_tabs_and_toggled_for_toggles() {
    let mut inactive_tab = hit(
        Some("tab.inbox"),
        0.0,
        0.0,
        80.0,
        24.0,
        Some("tab"),
        Some("Inbox"),
    );
    inactive_tab.press = true;
    inactive_tab.checked = Some(false);

    let mut active_tab = hit(
        Some("tab.chat"),
        80.0,
        0.0,
        80.0,
        24.0,
        Some("tab"),
        Some("Chat"),
    );
    active_tab.press = true;
    active_tab.checked = Some(true);

    let mut checkbox = hit(
        Some("pref.reduce"),
        0.0,
        30.0,
        80.0,
        20.0,
        Some("checkbox"),
        Some("Reduce motion"),
    );
    checkbox.press = true;
    checkbox.checked = Some(true);

    let mut radio = hit(
        Some("mode.dark"),
        0.0,
        60.0,
        80.0,
        20.0,
        Some("radio"),
        Some("Dark"),
    );
    radio.press = true;
    radio.checked = Some(false);

    let scene = Scene::default().with_hits(vec![inactive_tab, active_tab, checkbox, radio]);
    let update = build_tree_update(&scene, None, (200, 100), 1.0);

    let inactive = by_key(&update, "tab.inbox");
    assert_eq!(inactive.role(), Role::Tab);
    assert_eq!(inactive.is_selected(), Some(false));
    assert_eq!(inactive.toggled(), None);

    let active = by_key(&update, "tab.chat");
    assert_eq!(active.role(), Role::Tab);
    assert_eq!(active.is_selected(), Some(true));
    assert_eq!(active.toggled(), None);

    let checked = by_key(&update, "pref.reduce");
    assert_eq!(checked.role(), Role::CheckBox);
    assert_eq!(checked.is_selected(), None);
    assert_eq!(checked.toggled(), Some(Toggled::True));

    let unchecked = by_key(&update, "mode.dark");
    assert_eq!(unchecked.role(), Role::RadioButton);
    assert_eq!(unchecked.is_selected(), None);
    assert_eq!(unchecked.toggled(), Some(Toggled::False));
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
fn anonymous_hit_regions_are_not_exposed() {
    let mut msg = hit(Some("msg.hit.1.s9.17.7"), 0.0, 0.0, 50.0, 12.0, None, None);
    msg.press = true;
    let drag = hit(Some("titlebar.drag"), 0.0, 0.0, 50.0, 12.0, None, None);
    let mut labelled = hit(Some("rail.home"), 0.0, 20.0, 20.0, 20.0, None, Some("Home"));
    labelled.press = true;
    let mut focusable = hit(Some("composer"), 0.0, 40.0, 20.0, 20.0, None, None);
    focusable.focusable = true;
    let mut empty_label = hit(Some("msg.hit.2"), 0.0, 60.0, 20.0, 20.0, None, Some(""));
    empty_label.press = true;
    let scene = Scene::default().with_hits(vec![msg, drag, labelled, focusable, empty_label]);
    let update = build_tree_update(&scene, None, (100, 100), 1.0);
    assert_eq!(exposed_keys(&update), ["rail.home", "composer"]);
    assert_eq!(update.nodes.len(), 3);
}

#[test]
fn duplicate_key_prefers_higher_layer_overlay() {
    let mut base = hit(
        Some("close"),
        0.0,
        0.0,
        20.0,
        20.0,
        Some("button"),
        Some("Close base"),
    );
    base.press = true;
    base.focusable = true;
    let mut overlay = hit(
        Some("close"),
        100.0,
        50.0,
        30.0,
        30.0,
        Some("button"),
        Some("Close dialog"),
    );
    overlay.press = true;
    overlay.focusable = true;
    overlay.layer = 1;
    let scene = Scene::default().with_hits(vec![base, overlay]);
    let update = build_tree_update(&scene, Some("close"), (400, 300), 1.0);
    assert_eq!(exposed_keys(&update), ["close"]);
    assert_eq!(update.nodes.len(), 2);
    let close = by_key(&update, "close");
    assert_eq!(close.label(), Some("Close dialog"));
    assert_eq!(
        close.bounds(),
        Some(Rect {
            x0: 100.0,
            y0: 50.0,
            x1: 130.0,
            y1: 80.0
        })
    );
    assert_eq!(update.focus, id_by_key(&update, "close"));
}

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

#[test]
fn separator_nodes_expose_orientation_from_role_or_key() {
    let mut col = hit(
        Some("resize.split.col.2"),
        0.0,
        0.0,
        6.0,
        100.0,
        Some("separator"),
        Some("Resize split columns"),
    );
    col.focusable = true;
    let mut row = hit(
        Some("resize.split.row.4"),
        0.0,
        0.0,
        100.0,
        6.0,
        Some("separator"),
        Some("Resize split rows"),
    );
    row.focusable = true;
    let mut splitter = hit(
        Some("splitter"),
        0.0,
        0.0,
        6.0,
        100.0,
        Some("splitter-vertical"),
        Some("Resize"),
    );
    splitter.focusable = true;
    let scene = Scene::default().with_hits(vec![col, row, splitter]);
    let update = build_tree_update(&scene, None, (400, 300), 1.0);
    assert_eq!(
        by_key(&update, "resize.split.col.2").orientation(),
        Some(Orientation::Vertical)
    );
    assert_eq!(
        by_key(&update, "resize.split.row.4").orientation(),
        Some(Orientation::Horizontal)
    );
    assert_eq!(
        by_key(&update, "splitter").orientation(),
        Some(Orientation::Horizontal)
    );
}

#[test]
fn focusable_nodes_support_blur_and_combobox_supports_expand() {
    let mut input = hit(
        Some("combo"),
        0.0,
        0.0,
        80.0,
        24.0,
        Some("combobox"),
        Some("Model"),
    );
    input.press = true;
    input.focusable = true;
    let scene = Scene::default().with_hits(vec![input]);
    let update = build_tree_update(&scene, None, (200, 100), 1.0);
    let combo = by_key(&update, "combo");
    assert_eq!(combo.role(), Role::ComboBox);
    assert!(combo.supports_action(Action::Click));
    assert!(combo.supports_action(Action::Expand));
    assert!(combo.supports_action(Action::Collapse));
    assert!(combo.supports_action(Action::Focus));
    assert!(combo.supports_action(Action::Blur));
}
