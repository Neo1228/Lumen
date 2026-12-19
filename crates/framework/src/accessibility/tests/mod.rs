#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

mod actions;
mod app_roles;
mod bench;
mod hierarchy;
mod incremental;
mod roles;
mod signature;
mod statics;
mod tree;

use crate::accessibility::{AccessTree, TreeInput};
use accesskit::{Node, NodeId, TreeUpdate};
use lumen_ui::{HitTarget, Rect as LogicalRect};

pub(super) fn hit(
    key: Option<&str>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    role: Option<&str>,
    label: Option<&str>,
) -> HitTarget {
    let mut target = HitTarget::new(LogicalRect::new(x, y, w, h));
    target.key = key.map(Into::into);
    target.role = role.map(Into::into);
    target.label = label.map(Into::into);
    target
}

pub(super) fn node(update: &TreeUpdate, id: NodeId) -> &Node {
    update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == id)
        .map(|(_, node)| node)
        .expect("node present")
}

/// The node whose author id is `key`.
pub(super) fn by_key<'a>(update: &'a TreeUpdate, key: &str) -> &'a Node {
    update
        .nodes
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.author_id() == Some(key))
        .unwrap_or_else(|| panic!("no node for {key}"))
}

/// The id of the node whose author id is `key`.
pub(super) fn id_by_key(update: &TreeUpdate, key: &str) -> NodeId {
    update
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(key))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("no node for {key}"))
}

/// Keys of the exposed elements, in update order.
pub(super) fn exposed_keys(update: &TreeUpdate) -> Vec<&str> {
    update
        .nodes
        .iter()
        .filter_map(|(_, node)| node.author_id())
        .collect()
}

pub(super) fn input<'a>(
    scene: &'a lumen_ui::Scene,
    focused: Option<&'a str>,
    window_px: (u32, u32),
    scale: f32,
) -> TreeInput<'a> {
    TreeInput {
        scene,
        focused_key: focused,
        window_px,
        scale,
        title: None,
    }
}

/// A fresh tree's first (full) update for `scene`.
pub(super) fn build_tree_update(
    scene: &lumen_ui::Scene,
    focused_key: Option<&str>,
    window_px: (u32, u32),
    scale: f32,
) -> TreeUpdate {
    AccessTree::default().full(&input(scene, focused_key, window_px, scale))
}

/// [`crate::accessibility::tree_signature`] without a window title.
pub(super) fn tree_signature(
    scene: &lumen_ui::Scene,
    focused_key: Option<&str>,
    window_px: (u32, u32),
    scale: f32,
) -> u64 {
    crate::accessibility::tree_signature(scene, focused_key, window_px, scale, None)
}
