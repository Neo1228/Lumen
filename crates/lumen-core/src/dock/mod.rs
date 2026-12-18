//! Nested split dock model for Lumen.
//!
//! Group `0` is the primary tab model owned by the caller. Every other group
//! lives in `SplitDock::groups` and is referenced by a leaf in the binary
//! split tree. The tree allows arbitrary nested horizontal/vertical splits.
//!
//! Concerns: `tree` the split tree, `geometry` pane rectangles, seams and
//! drop zones, `split_dock` the tab/group operations, `persist` serde and
//! repair of untrusted layouts.

mod geometry;
mod persist;
mod split_dock;
#[cfg(test)]
mod tests;
mod tree;

pub use geometry::{DockGeometry, DockRect, DockSeam};
pub use split_dock::{DockFault, SplitDock};
pub use tree::DockLayout;

use serde::{Deserialize, Serialize};

pub const PRIMARY_GROUP: u32 = 0;
const MIN_RATIO: f32 = 0.15;
const MAX_RATIO: f32 = 0.85;
const DEFAULT_RATIO: f32 = 0.5;

/// Orientation of a split node. `Horizontal` places children side by side;
/// `Vertical` stacks them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitAxis {
    #[default]
    Horizontal,
    Vertical,
}

/// Edge of a target pane where a dragged tab creates a new split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockEdge {
    Left,
    Right,
    Top,
    Bottom,
}

impl DockEdge {
    pub const fn axis(self) -> SplitAxis {
        match self {
            Self::Left | Self::Right => SplitAxis::Horizontal,
            Self::Top | Self::Bottom => SplitAxis::Vertical,
        }
    }

    pub(crate) const fn new_group_first(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }
}

/// Drop target computed from pointer position over the dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockDropZone {
    Center(u32),
    Edge(u32, DockEdge),
}
