//! Dock layout of the main area: pane placement, the draggable seams and the drop-target overlay.

use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::{FS_SMALL, RADIUS_MD, RADIUS_XS, fg_text};
use crate::view::widgets::is_hovered;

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
    let active = state.input().drag_split == Some(seam.id) || is_hovered(state, &key);
    // main.css:2488-2525 `.panel-drag-handle.is-gutter`: a 1px `--split-divider` line at rest;
    // hovered/dragged it becomes 2px in `--split-divider-hover` (85% over --card light, 100%
    // dark) on a 10px band tinted `--split-divider-hover` at 6% (light) / 14% (dark).
    let color = if active {
        crate::theme_tokens::mix(
            t().split_divider_hover,
            t().card,
            if t().dark { 100.0 } else { 85.0 },
        )
    } else {
        t().split_divider
    };
    let line_w = if active { 2.0 } else { 1.0 };
    let band_alpha: u8 = if t().dark { 36 } else { 15 };
    let band_color = Color::rgba(
        t().split_divider_hover.r,
        t().split_divider_hover.g,
        t().split_divider_hover.b,
        band_alpha,
    );
    let key_for_press = key.clone();
    let focus_seam = move |s: &mut State| s.focus_resize_seam(&key_for_press);
    match seam.axis {
        crate::dock::SplitAxis::Horizontal => col()
            .key(key)
            .role("separator")
            .label(tr("shell.dock.resize_cols"))
            .focusable(true)
            .size(Size::Fixed(seam.rect.w), Size::Fixed(seam.rect.h))
            .absolute(seam.rect.x, seam.rect.y)
            .align(Align::Center)
            .on_press(focus_seam)
            .then_if(active, |el| {
                el.child(
                    row()
                        .size(Size::Fixed(10.0), Size::Fixed(seam.rect.h))
                        .absolute((seam.rect.w - 10.0) / 2.0, 0.0)
                        .fill(band_color)
                        .radius(RADIUS_XS),
                )
            })
            .child(
                row()
                    .size(Size::Fixed(line_w), Size::Fixed(seam.rect.h))
                    .fill(color),
            ),
        crate::dock::SplitAxis::Vertical => row()
            .key(key)
            .role("separator")
            .label(tr("shell.dock.resize_rows"))
            .focusable(true)
            .size(Size::Fixed(seam.rect.w), Size::Fixed(seam.rect.h))
            .absolute(seam.rect.x, seam.rect.y)
            .center()
            .on_press(focus_seam)
            .then_if(active, |el| {
                el.child(
                    col()
                        .size(Size::Fixed(seam.rect.w), Size::Fixed(10.0))
                        .absolute(0.0, (seam.rect.h - 10.0) / 2.0)
                        .fill(band_color)
                        .radius(RADIUS_XS),
                )
            })
            .child(
                col()
                    .size(Size::Fixed(seam.rect.w), Size::Fixed(line_w))
                    .fill(color),
            ),
    }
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
