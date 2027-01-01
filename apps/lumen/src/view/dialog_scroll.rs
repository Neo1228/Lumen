//! Dialogs taller than the window: the header and footer stay put and the body scrolls.

use lumen_framework::Position;

use crate::view::prelude::*;
use crate::view::widgets::{ScrollThumb, scroll_thumb, thumb_len};
use crate::view::theme::{SPACE_XL};

/// Space kept between a dialog panel and the window edge.
pub(in crate::view) const DIALOG_MARGIN: f32 = SPACE_XL;

/// Summed height of a column whose children all have fixed heights.
pub(in crate::view) fn content_height(col: &El) -> f32 {
    let flow = || {
        col.children
            .iter()
            .filter(|child| child.style.position == Position::Flow)
    };
    let heights: f32 = flow()
        .filter_map(|child| match child.style.height {
            Size::Fixed(h) => Some(h),
            _ => None,
        })
        .sum();
    let gaps = col.style.gap * flow().count().saturating_sub(1) as f32;
    heights + gaps + col.style.padding.top + col.style.padding.bottom
}

/// `body` (a column of fixed-height blocks, `width` wide) in a viewport of at most `view_h`.
/// Returns the element, its height and how far it is scrolled.
pub(in crate::view) fn scroll_body(
    state: &State,
    key: &str,
    body: El,
    width: f32,
    view_h: f32,
) -> (El, f32, f32) {
    let content_h = content_height(&body);
    if content_h <= view_h {
        let body = body.size(Size::Fixed(width), Size::Fixed(view_h));
        return (body, view_h, 0.0);
    }
    let offset = state.report_dialog_extent(content_h, view_h);
    let thumb_h = thumb_len(view_h, view_h, content_h);
    let thumb_y = (view_h - thumb_h) * (offset / (content_h - view_h));
    let viewport = col()
        .key(format!("{key}.dialog_scroll"))
        .size(Size::Fixed(width), Size::Fixed(view_h))
        .clip()
        .child(
            body.size(Size::Fixed(width), Size::Fixed(content_h))
                .absolute(0.0, -offset),
        )
        .child(scroll_thumb(
            ScrollThumb::Sleek,
            width - 6.0,
            0.0,
            view_h,
            thumb_h,
            thumb_y,
        ));
    (viewport, view_h, offset)
}

/// What [`fit_panel`] did to a panel.
pub(in crate::view) struct Fitted {
    pub(in crate::view) panel: El,
    /// Panel height after fitting.
    pub(in crate::view) panel_h: f32,
    /// How far the body is scrolled: subtract it from positions inside the body.
    pub(in crate::view) offset: f32,
}

/// Keep a dialog inside a window `height` tall. A panel of `panel_h` that does not fit keeps its
/// first `header` and last `footer` blocks and scrolls the blocks between them. Blocks must have
/// fixed heights; absolutely placed children (close buttons, popovers) stay where they are.
pub(in crate::view) fn fit_panel(
    state: &State,
    key: &str,
    mut panel: El,
    panel_w: f32,
    panel_h: f32,
    height: f32,
    (header, footer): (usize, usize),
) -> Fitted {
    let max_h = height - 2.0 * DIALOG_MARGIN;
    if panel_h <= max_h {
        return Fitted {
            panel,
            panel_h,
            offset: 0.0,
        };
    }
    let (mut flow, floating): (Vec<El>, Vec<El>) = std::mem::take(&mut panel.children)
        .into_iter()
        .partition(|child| child.style.position == Position::Flow);
    let header = header.min(flow.len());
    let mut middle = flow.split_off(header);
    let tail = middle.split_off(middle.len().saturating_sub(footer));
    let padding = panel.style.padding;
    let gap = panel.style.gap;
    let inner = panel_w - padding.left - padding.right - 2.0;
    let fixed: f32 = flow
        .iter()
        .chain(&tail)
        .filter_map(|child| match child.style.height {
            Size::Fixed(h) => Some(h + gap),
            _ => None,
        })
        .sum();
    let view_h = (max_h - fixed - padding.top - padding.bottom - 2.0).max(40.0);
    let body = col().gap(gap).children(middle);
    let (viewport, _, offset) = scroll_body(state, key, body, inner, view_h);
    flow.push(viewport);
    flow.extend(tail);
    flow.extend(floating);
    Fitted {
        panel: panel.children(flow),
        panel_h: max_h,
        offset,
    }
}
