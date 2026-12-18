//! Updates carry only what changed; ids are stable across frames.

use super::{by_key, hit, id_by_key, input};
use crate::accessibility::AccessTree;
use lumen_ui::Scene;

fn rows(count: usize) -> Scene {
    let mut scene = Scene::default();
    for i in 0..count {
        let key = format!("row.{i}");
        let mut row = hit(
            Some(&key),
            0.0,
            i as f32 * 20.0,
            100.0,
            18.0,
            Some("button"),
            Some(&key),
        );
        row.press = true;
        scene.hits.push(row);
    }
    scene
}

#[test]
fn only_changed_nodes_are_sent_and_ids_do_not_move() {
    let mut tree = AccessTree::default();
    let mut scene = rows(50);
    let first = tree.update(&input(&scene, None, (100, 100), 1.0));
    assert_eq!(first.nodes.len(), 51);
    assert!(first.tree.is_some(), "the first update names the root");
    let third = id_by_key(&first, "row.3");

    // Nothing changed: an empty update (focus only).
    let idle = tree.update(&input(&scene, None, (100, 100), 1.0));
    assert!(idle.nodes.is_empty());
    assert!(idle.tree.is_none());

    // One label changes.
    scene.hits[3].label = Some("renamed".into());
    let one = tree.update(&input(&scene, None, (100, 100), 1.0));
    assert_eq!(one.nodes.len(), 1);
    assert_eq!(by_key(&one, "row.3").label(), Some("renamed"));
    assert_eq!(
        id_by_key(&one, "row.3"),
        third,
        "the id is derived from the key"
    );

    // A row is removed: the root (its children changed) is the only node sent.
    scene.hits.remove(10);
    let removed = tree.update(&input(&scene, None, (100, 100), 1.0));
    assert_eq!(removed.nodes.len(), 1);
    assert_eq!(removed.nodes[0].0, accesskit::NodeId(0));
    assert_eq!(removed.nodes[0].1.children().len(), 49);

    // Focus moving alone sends no nodes but moves the focus.
    let focused = tree.update(&input(&scene, Some("row.3"), (100, 100), 1.0));
    assert!(focused.nodes.is_empty());
    assert_eq!(focused.focus, third);
}

#[test]
fn a_full_rebuild_resends_everything_with_the_same_ids() {
    let mut tree = AccessTree::default();
    let scene = rows(5);
    let before = tree.update(&input(&scene, None, (100, 100), 1.0));
    let again = tree.full(&input(&scene, None, (100, 100), 1.0));
    assert_eq!(again.nodes.len(), 6);
    assert!(again.tree.is_some());
    for (id, node) in &again.nodes {
        let key = node.author_id();
        if let Some(key) = key {
            assert_eq!(*id, id_by_key(&before, key));
        }
    }
}

#[test]
fn inserting_a_row_adds_one_node_and_changes_the_parent() {
    let mut tree = AccessTree::default();
    let mut scene = rows(4);
    tree.update(&input(&scene, None, (100, 100), 1.0));
    let mut extra = hit(
        Some("row.new"),
        0.0,
        90.0,
        100.0,
        18.0,
        Some("button"),
        Some("new"),
    );
    extra.press = true;
    scene.hits.insert(2, extra);
    let update = tree.update(&input(&scene, None, (100, 100), 1.0));
    let mut keys: Vec<_> = update
        .nodes
        .iter()
        .map(|(_, n)| n.author_id().unwrap_or("<root>"))
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["<root>", "row.new"]);
    let root = &update
        .nodes
        .iter()
        .find(|(id, _)| *id == accesskit::NodeId(0))
        .unwrap()
        .1;
    assert_eq!(
        root.children()[2],
        id_by_key(&update, "row.new"),
        "document order is kept"
    );
}

#[test]
fn colliding_hashes_still_get_distinct_ids() {
    // Many keys: the id table must keep them apart whatever the hash does.
    let mut tree = AccessTree::default();
    let scene = rows(3000);
    let update = tree.update(&input(&scene, None, (100, 100), 1.0));
    let mut ids: Vec<u64> = update.nodes.iter().map(|(id, _)| id.0).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3001);
}

#[test]
fn five_hundred_scene_switches_keep_the_id_tables_bounded() {
    let mut tree = AccessTree::default();
    for scene_index in 0..500usize {
        let mut scene = Scene::default();
        for i in 0..10 {
            let key = format!("scene.{scene_index}.row.{i}");
            let mut row = hit(
                Some(&key),
                0.0,
                i as f32 * 20.0,
                100.0,
                18.0,
                Some("button"),
                Some(&key),
            );
            row.press = true;
            scene.hits.push(row);
        }
        tree.update(&input(&scene, None, (100, 300), 1.0));
        let (ids, keys) = tree.table_lens();
        assert!(
            ids <= 16 && keys <= 16,
            "scene {scene_index}: ids={ids} keys={keys}"
        );
    }
}
