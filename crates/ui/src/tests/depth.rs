//! Pathologically deep trees: layout, the runtime walks and `Drop` must not
//! depend on the thread's stack size.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::el::{El, MAX_TREE_DEPTH, col, text};
use crate::geometry::{Color, Size};
use crate::scene::build_scene;

/// `depth` nested filled columns around one text leaf; the key of the column at
/// nesting level `i` is `n{i}` (level 0 is the root).
fn chain(depth: usize) -> El {
    let mut node = text("leaf").key("leaf");
    for level in (0..depth).rev() {
        node = col()
            .key(format!("n{level}"))
            .fill(Color::rgb(1, 2, 3))
            .size(Size::Fixed(100.0), Size::Fixed(100.0))
            .child(node);
    }
    node
}

#[test]
fn chain_beyond_the_cap_lays_out_without_overflowing_the_stack() {
    // The layout recursion costs ~5 KiB a level in a debug build; this test thread
    // has 2 MiB, so an uncapped walk of 100_000 levels aborts the whole test binary.
    let tree = chain(100_000);
    let scene = build_scene(&tree, 100.0, 100.0);
    // Levels 0..=MAX_TREE_DEPTH paint themselves; the children below are skipped.
    assert_eq!(scene.rects.len(), MAX_TREE_DEPTH + 1);
    assert!(scene.texts.is_empty(), "the leaf sits below the cap");
    assert_eq!(scene.hits.len(), MAX_TREE_DEPTH + 1);
}

#[test]
fn truncation_below_the_cap_is_reported_once_not_silently() {
    let _ = build_scene(&chain(MAX_TREE_DEPTH + 5), 100.0, 100.0);
    assert!(crate::layout::depth_truncation_reported());
}

#[test]
fn dropping_a_million_deep_chain_is_iterative() {
    let tree = chain(1_000_000);
    drop(tree);
}
