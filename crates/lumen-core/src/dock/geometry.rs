//! Pane rectangles, resize seams and drop-zone hit testing.

use super::tree::{DockLayout, clamp_ratio};
use super::{DockDropZone, DockEdge, SplitAxis};

/// Logical rectangle in card-local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl DockRect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// Interactive resize seam for a split node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockSeam {
    pub id: u32,
    pub axis: SplitAxis,
    pub rect: DockRect,
    pub node_rect: DockRect,
}

/// Resolved geometry for every group pane and split seam.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DockGeometry {
    pub groups: Vec<(u32, DockRect)>,
    pub seams: Vec<DockSeam>,
}

impl DockGeometry {
    pub fn group(&self, id: u32) -> Option<DockRect> {
        self.groups
            .iter()
            .find(|(group, _)| *group == id)
            .map(|(_, rect)| *rect)
    }

    pub fn seam(&self, id: u32) -> Option<DockSeam> {
        self.seams.iter().find(|seam| seam.id == id).copied()
    }

    /// Resolve a drop zone from a card-local point. Edges are a band of
    /// `edge_px` inside each group; the middle is a tab-move target.
    pub fn drop_zone(&self, x: f32, y: f32, edge_px: f32) -> Option<DockDropZone> {
        for (group, rect) in self.groups.iter().rev() {
            if !rect.contains(x, y) {
                continue;
            }
            let edge_x = edge_band(rect.w, edge_px);
            let edge_y = edge_band(rect.h, edge_px);
            if x - rect.x <= edge_x {
                return Some(DockDropZone::Edge(*group, DockEdge::Left));
            }
            if rect.x + rect.w - x <= edge_x {
                return Some(DockDropZone::Edge(*group, DockEdge::Right));
            }
            if y - rect.y <= edge_y {
                return Some(DockDropZone::Edge(*group, DockEdge::Top));
            }
            if rect.y + rect.h - y <= edge_y {
                return Some(DockDropZone::Edge(*group, DockEdge::Bottom));
            }
            return Some(DockDropZone::Center(*group));
        }
        None
    }
}

fn edge_band(extent: f32, edge_px: f32) -> f32 {
    let limit = edge_px.max(1.0);
    let quarter = extent * 0.25;
    if limit < 12.0 {
        quarter.min(limit).max(1.0)
    } else {
        quarter.clamp(12.0, limit)
    }
}

pub(super) fn layout_geometry(
    layout: &DockLayout,
    rect: DockRect,
    gap: f32,
    geometry: &mut DockGeometry,
) {
    let (id, axis, ratio, first, second) = match layout {
        DockLayout::Leaf { group } => {
            geometry.groups.push((*group, rect));
            return;
        }
        DockLayout::Split {
            id,
            axis,
            ratio,
            first,
            second,
        } => (*id, *axis, clamp_ratio(*ratio), first, second),
    };
    // Along the split axis: `extent` is the node size, `first_len` the first child's share.
    let extent = match axis {
        SplitAxis::Horizontal => rect.w,
        SplitAxis::Vertical => rect.h,
    };
    let gap = gap.clamp(0.0, (extent - 1.0).max(0.0));
    let usable = (extent - gap).max(0.0);
    let first_len = usable * ratio;
    let (first_rect, seam_rect, second_rect) = match axis {
        SplitAxis::Horizontal => (
            DockRect {
                w: first_len,
                ..rect
            },
            DockRect {
                x: rect.x + first_len,
                w: gap,
                ..rect
            },
            DockRect {
                x: rect.x + first_len + gap,
                w: usable - first_len,
                ..rect
            },
        ),
        SplitAxis::Vertical => (
            DockRect {
                h: first_len,
                ..rect
            },
            DockRect {
                y: rect.y + first_len,
                h: gap,
                ..rect
            },
            DockRect {
                y: rect.y + first_len + gap,
                h: usable - first_len,
                ..rect
            },
        ),
    };
    geometry.seams.push(DockSeam {
        id,
        axis,
        rect: seam_rect,
        node_rect: rect,
    });
    layout_geometry(first, first_rect, gap, geometry);
    layout_geometry(second, second_rect, gap, geometry);
}
