//! Dock layout of the main area: pane placement, the draggable seams and the drop-target overlay.

use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::{FS_SMALL, RADIUS_MD, fg_text};

/// Positions a dock pane at its rect. The card clips its panes to its own rounded corners
/// (`overflow: hidden`, `El::clip_rounded`), so a pane at the card's bottom edge needs no radius.
pub(super) fn place_dock_pane(
    pane: El,
    rect: &crate::dock::DockRect,
    _card: (f32, f32),
    _inspector_open: bool,
) -> El {
    pane.absolute(rect.x, rect.y).clip()
}

/// The draggable split seam between two panes (1px line at rest, 2px on a 10px band when active).
pub(super) fn dock_seam(state: &State, seam: &crate::dock::DockSeam) -> El {
    // Axis segment lets the window cursor pick RowResize vs ColResize for the seam.
    let axis_key = match seam.axis {
        crate::dock::SplitAxis::Horizontal => "col",
        crate::dock::SplitAxis::Vertical => "row",
    };
    let key = format!("resize.split.{axis_key}.{}", seam.id);
    let active = state.input().drag_split == Some(seam.id) || state.seam_hot(&key);
    let orientation = match seam.axis {
        crate::dock::SplitAxis::Horizontal => {
            crate::view::widgets::drag::ResizeOrientation::Vertical
        }
        crate::dock::SplitAxis::Vertical => {
            crate::view::widgets::drag::ResizeOrientation::Horizontal
        }
    };
    let key_for_press = key.clone();
    crate::view::widgets::drag::ResizeHandle::new(&key, orientation, seam.rect.w, seam.rect.h)
        .position(seam.rect.x, seam.rect.y)
        .active(active)
        // At rest a pane seam is the same hairline as every other border.
        .rest_color(t().sidebar_border)
        .on_press(move |s: &mut State| s.focus_resize_seam(&key_for_press))
        .build()
}

/// Drop-target highlight while a tab is dragged over a pane (whole pane, or the half an edge
/// drop would take).
pub(super) fn dock_drop_overlay(
    geometry: &crate::dock::DockGeometry,
    zone: crate::dock::DockDropZone,
) -> Option<El> {
    let overlay_rect = match zone {
        crate::dock::DockDropZone::Center(group) => geometry.group(group).map(|r| (r, false)),
        crate::dock::DockDropZone::Edge(group, edge) => geometry.group(group).map(|r| {
            let half = match edge {
                crate::dock::DockEdge::Left => crate::dock::DockRect {
                    x: r.x,
                    y: r.y,
                    w: r.w * 0.5,
                    h: r.h,
                },
                crate::dock::DockEdge::Right => crate::dock::DockRect {
                    x: r.x + r.w * 0.5,
                    y: r.y,
                    w: r.w * 0.5,
                    h: r.h,
                },
                crate::dock::DockEdge::Top => crate::dock::DockRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h * 0.5,
                },
                crate::dock::DockEdge::Bottom => crate::dock::DockRect {
                    x: r.x,
                    y: r.y + r.h * 0.5,
                    w: r.w,
                    h: r.h * 0.5,
                },
            };
            (half, true)
        }),
    };
    let (rect, is_edge) = overlay_rect?;
    let mut overlay = row()
        .size(Size::Fixed(rect.w), Size::Fixed(rect.h))
        .absolute(rect.x, rect.y)
        .fill(fg_u8(if is_edge { 12 } else { 4 }))
        .border(t().primary, 2.0)
        .radius(RADIUS_MD)
        .center();
    if is_edge {
        overlay = overlay.child(El::text(tr("shell.dock.split_here"), FS_SMALL, fg_text()));
    }
    Some(overlay)
}
