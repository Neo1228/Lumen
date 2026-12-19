//! `#[ignore]`d timing probes: `cargo test -p lumen --release a11y_bench -- --ignored --nocapture`.

#![allow(clippy::print_stdout, reason = "this module's job is to print")]

use std::time::Instant;

use super::{hit, input, tree_signature};
use crate::accessibility::AccessTree;
use lumen_ui::Scene;

fn scene_with(count: usize) -> Scene {
    let mut scene = Scene::default();
    for i in 0..count {
        let key = format!("row.{i}");
        let mut target = hit(
            Some(&key),
            0.0,
            i as f32 * 20.0,
            100.0,
            18.0,
            Some("button"),
            Some("row"),
        );
        target.press = true;
        scene.hits.push(target);
    }
    scene
}

#[test]
#[ignore = "timing probe"]
fn a11y_bench() {
    for count in [500, 5_000, 20_000] {
        let scene = scene_with(count);
        let t = Instant::now();
        let signature = tree_signature(&scene, Some("row.3"), (800, 600), 2.0);
        let sign = t.elapsed();
        let t = Instant::now();
        let mut tree = AccessTree::default();
        let update = tree.full(&input(&scene, Some("row.3"), (800, 600), 2.0));
        let build = t.elapsed();
        assert_eq!(update.nodes.len(), count + 1);
        // One label changes: the incremental update carries one node.
        let mut changed = scene.clone();
        changed.hits[7].label = Some("changed".into());
        let t = Instant::now();
        let delta = tree.update(&input(&changed, Some("row.3"), (800, 600), 2.0));
        let incremental = t.elapsed();
        assert_eq!(delta.nodes.len(), 1);
        println!(
            "a11y n={count}: signature {sign:?}, full {build:?}, incremental {incremental:?} ({signature:x})"
        );
    }
}

/// A busy transcript: `count` plain containers each holding one painted line of text.
fn text_scene(count: usize) -> Scene {
    let mut scene = Scene::default();
    for i in 0..count {
        let key = format!("block.{i}");
        let y = i as f32 * 20.0;
        scene.hits.push(hit(
            Some(&key),
            0.0,
            y,
            700.0,
            18.0,
            Some("group"),
            Some("block"),
        ));
        scene.texts.push(lumen_ui::TextPrimitive::new(
            lumen_ui::Rect::new(0.0, y, 700.0, 18.0),
            format!("line {i} of the answer"),
            14.0,
            lumen_ui::Color::rgb(1, 1, 1),
        ));
    }
    scene
}

#[test]
#[ignore = "timing probe"]
fn a11y_static_text_bench() {
    for count in [500, 5_000] {
        let scene = text_scene(count);
        let window = (800, 20_000_000);
        let t = Instant::now();
        let signature = tree_signature(&scene, None, window, 1.0);
        let sign = t.elapsed();
        let t = Instant::now();
        let update = AccessTree::default().full(&input(&scene, None, window, 1.0));
        let build = t.elapsed();
        println!(
            "a11y static text n={count}: signature {sign:?}, full {build:?}, nodes {} ({signature:x})",
            update.nodes.len()
        );
    }
}
