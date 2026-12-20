use super::{hit, tree_signature};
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
