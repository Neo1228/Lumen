//! Native OS accessibility tree projection.
//!
//! `AccessTree` turns a rendered Lumen [`Scene`](lumen_ui::Scene) into
//! AccessKit [`TreeUpdate`](accesskit::TreeUpdate)s: a real hierarchy (parent
//! and child from the layout containers), stable node ids derived from element
//! keys, and incremental updates that carry only the nodes that changed. The
//! builder is pure, so it is tested without a window or platform adapter.

mod actions;
mod lines;
mod nodes;
mod roles;
mod signature;
mod statics;
mod text;
mod tree;

#[cfg(test)]
mod tests;

pub(crate) use actions::{apply_action, text_keys, wheel_step};
pub(crate) use signature::tree_signature;
pub(crate) use tree::{AccessTree, TreeInput};

/// The full AccessKit tree for `scene`, as the platform's initial request receives it.
///
/// This is the same `TreeUpdate` the native adapter sends; apps and tests can build it without a
/// window to verify their semantics (roles, hierarchy, values, live regions, focus).
#[must_use]
pub fn tree_update(
    scene: &lumen_ui::Scene,
    focused_key: Option<&str>,
    window_px: (u32, u32),
    scale: f32,
    title: Option<&str>,
) -> accesskit::TreeUpdate {
    let mut tree = AccessTree::default();
    tree.full(&TreeInput {
        scene,
        focused_key,
        window_px,
        scale,
        title,
    })
}
