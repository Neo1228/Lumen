use super::{build_tree_update, hit, node, tree_signature};
use crate::accessibility::tree::ROOT_NODE_ID;
use lumen_ui::{Rect as LogicalRect, Scene};

#[test]
fn tree_signature_tracks_only_accessibility_relevant_changes() {
    let mut item = hit(
        Some("open"),
        10.0,
        20.0,
        80.0,
        30.0,
        Some("button"),
        Some("Open"),
    );
    item.press = true;
    let mut scene = Scene::default().with_hits(vec![item.clone()]);
    let base = tree_signature(&scene, None, (400, 300), 1.0);
    scene.tree = "unrelated debug tree".to_owned();
    scene.rects.push(lumen_ui::RectPrimitive::new(
        LogicalRect::new(0.0, 0.0, 1.0, 1.0),
        lumen_ui::Color::rgb(1, 2, 3),
    ));
    assert_eq!(tree_signature(&scene, None, (400, 300), 1.0), base);
    assert_ne!(tree_signature(&scene, Some("open"), (400, 300), 1.0), base);
    assert_ne!(tree_signature(&scene, None, (400, 300), 2.0), base);
    assert_ne!(tree_signature(&scene, None, (500, 300), 1.0), base);
    scene.hits[0].label = Some("Opened".into());
    assert_ne!(tree_signature(&scene, None, (400, 300), 1.0), base);
    scene.hits[0].label = item.label.clone();
    scene.hits[0].rect = LogicalRect::new(11.0, 20.0, 80.0, 30.0);
    assert_ne!(tree_signature(&scene, None, (400, 300), 1.0), base);
}

#[test]
fn titled_tree_labels_window_root_and_tracks_title_in_signature() {
    let scene = Scene::default();
    let mut tree = crate::accessibility::AccessTree::default();
    let update = tree.full(&crate::accessibility::TreeInput {
        scene: &scene,
        focused_key: None,
        window_px: (320, 200),
        scale: 1.0,
        title: Some(" Lumen "),
    });
    assert_eq!(node(&update, ROOT_NODE_ID).label(), Some("Lumen"));
    let untitled = build_tree_update(&scene, None, (320, 200), 1.0);
    assert_eq!(node(&untitled, ROOT_NODE_ID).label(), None);
    assert_ne!(
        crate::accessibility::tree_signature(&scene, None, (320, 200), 1.0, Some("Lumen")),
        tree_signature(&scene, None, (320, 200), 1.0)
    );
    assert_eq!(
        crate::accessibility::tree_signature(&scene, None, (320, 200), 1.0, Some("Lumen")),
        crate::accessibility::tree_signature(&scene, None, (320, 200), 1.0, Some(" Lumen "))
    );
}

#[test]
fn signature_tracks_hierarchy_values_and_scroll() {
    let mut item = hit(
        Some("field"),
        0.0,
        0.0,
        80.0,
        20.0,
        Some("textbox"),
        Some("Name"),
    );
    item.focusable = true;
    let mut scene = Scene::default().with_hits(vec![item]);
    let base = tree_signature(&scene, None, (100, 100), 1.0);
    scene.hits[0].access = Some(
        lumen_ui::AccessInfo::default()
            .with_value("Ada")
            .with_selection(1, 1)
            .into(),
    );
    let with_value = tree_signature(&scene, None, (100, 100), 1.0);
    assert_ne!(with_value, base);
    scene.hits[0].access = Some(
        lumen_ui::AccessInfo::default()
            .with_value("Ada")
            .with_selection(2, 2)
            .into(),
    );
    assert_ne!(
        tree_signature(&scene, None, (100, 100), 1.0),
        with_value,
        "caret moved"
    );
    scene.hits[0].parent = Some(0);
    let reparented = tree_signature(&scene, None, (100, 100), 1.0);
    scene.hits[0].parent = None;
    assert_ne!(tree_signature(&scene, None, (100, 100), 1.0), reparented);
}
