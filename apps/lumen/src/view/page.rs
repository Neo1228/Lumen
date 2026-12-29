//! Shared page chrome of the full-width pages (settings, inbox): a padded column and its scroll container.

use crate::view::prelude::*;
use crate::view::theme::SPACE_2XL;
use crate::view::theme::edges;
use crate::view::widgets::{ScrollThumb, scroll_thumb, thumb_len};

pub(super) fn page_column(_state: &State, main_w: f32, height: f32) -> (El, f32) {
    let horizontal_pad = if main_w < 380.0 {
        16.0
    } else if main_w < 480.0 {
        36.0
    } else {
        64.0
    };
    let content_w = (main_w - horizontal_pad)
        .clamp(0.0, 780.0)
        .min((main_w - 16.0).max(0.0));
    let page = col()
        .size(Size::Fixed(content_w), Size::Fixed(height))
        .padding(edges(0.0, SPACE_2XL, 0.0, SPACE_2XL))
        .gap(0.0)
        .clip();
    (page, content_w)
}

/// A scrolled page: `width` of content centred in a `pane_w`-wide viewport whose right-edge
/// 12px lane carries the sleek scrollbar thumb.
pub(super) fn scrollable_page(
    state: &State,
    region: Option<crate::state::ScrollRegion>,
    page: El,
    scroll: f32,
    width: f32,
    height: f32,
    pane_w: f32,
) -> El {
    scrollable_page_thumb(state, region, page, scroll, width, height, pane_w, true)
}

/// [`scrollable_page`] with the scroll thumb drawn only when `show_thumb` (a page whose
/// scrollbar stays hidden at rest passes whether the pointer is over it).
#[allow(clippy::too_many_arguments, reason = "geometry of one scroll viewport")]
pub(super) fn scrollable_page_thumb(
    state: &State,
    region: Option<crate::state::ScrollRegion>,
    mut page: El,
    scroll: f32,
    width: f32,
    height: f32,
    pane_w: f32,
    show_thumb: bool,
) -> El {
    let padding = page.style.padding;
    let gap = page.style.gap;
    let children: Vec<El> = std::mem::take(&mut page.children);
    let content_h = children
        .iter()
        .filter_map(|child| match child.style.height {
            Size::Fixed(h) => Some(h),
            _ => None,
        })
        .sum::<f32>()
        + padding.top
        + padding.bottom
        + gap * children.len().saturating_sub(1) as f32;
    if let Some(region) = region {
        state.report_scroll_extent(region, content_h, height);
    }
    let max_scroll = (content_h - height).max(0.0);
    let offset = scroll.clamp(0.0, max_scroll);
    let inner = col()
        .size(Size::Fixed(width), Size::Fixed(content_h.max(height)))
        .padding(padding)
        .gap(gap)
        .children(children);
    let pane_w = pane_w.max(width);
    let mut viewport = col()
        .size(Size::Fixed(pane_w), Size::Fixed(height))
        .clip()
        .child(inner.absolute(((pane_w - width) * 0.5).floor(), -offset));
    if max_scroll > 0.0 && show_thumb {
        let thumb_h = thumb_len(height, height, content_h);
        let thumb_y = (height - thumb_h) * (offset / max_scroll);
        viewport = viewport.child(scroll_thumb(
            ScrollThumb::Sleek,
            pane_w - 12.0,
            0.0,
            height,
            thumb_h,
            thumb_y,
        ));
    }
    viewport
}
