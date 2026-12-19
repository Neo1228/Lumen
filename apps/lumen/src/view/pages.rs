//! Host for the full pages that open over the main card (Stats, Session history, Artifacts,
//! Skills): header with close button, clipped scroll body and scrollbar thumb.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{PageKind, State};
use crate::theme_tokens::{APP_HEADER_H, STATUS_H};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::theme::{
    FS_SMALL, RADIUS_MD, canvas, dim, divider, edges, fg_text, frame_divider, muted,
    sidebar_surface,
};
use crate::view::widgets::{
    ScrollThumb, fixed_label, fixed_label_medium, fixed_label_semibold, hairline, is_hovered,
    scroll_thumb, spacer, thumb_len,
};

const PAGE_HEADER_H: f32 = 54.0;

/// The open page covering the centre card, if any.
pub(in crate::view) fn page_overlay(state: &State, _width: f32, height: f32) -> Option<El> {
    let kind = state.page()?;
    let widths = state.layout_widths();
    let page_w = widths.main.max(320.0);
    let page_h = (height - STATUS_H - APP_HEADER_H).max(220.0);
    let body_h = (page_h - PAGE_HEADER_H - 1.0).max(80.0);
    let pad_x = if page_w < 520.0 { 16.0 } else { 28.0 };
    let content_w = (page_w - pad_x * 2.0).clamp(220.0, 920.0);
    let (body, content_h) = match kind {
        PageKind::Stats => crate::view::stats::stats_body(state, content_w),
        PageKind::History => crate::view::history::history_body(state, content_w),
        PageKind::Artifacts => crate::view::artifacts::artifacts_body(state, content_w),
        PageKind::Skills => crate::view::skills::skills_body(state, content_w),
    };
    let total_h = content_h.max(body_h);
    state.report_page_extent(total_h, body_h);
    let max_scroll = (total_h - body_h).max(0.0);
    let offset = state.page_scroll().clamp(0.0, max_scroll);
    let inner = row()
        .size(Size::Fixed(page_w), Size::Fixed(total_h))
        .justify(Justify::Center)
        .align(Align::Start)
        .child(body);
    let mut viewport = col()
        .size(Size::Fixed(page_w), Size::Fixed(body_h))
        .clip()
        .child(inner.absolute(0.0, -offset));
    if max_scroll > 0.0 {
        let thumb_h = thumb_len(body_h, body_h, total_h);
        let thumb_y = (body_h - thumb_h) * (offset / max_scroll);
        viewport = viewport.child(scroll_thumb(
            ScrollThumb::Sleek,
            page_w - 12.0,
            0.0,
            body_h,
            thumb_h,
            thumb_y,
        ));
    }
    let header = page_header(state, kind, page_w);
    let surface = col()
        .key(format!("page.surface.{}", kind.key()))
        .role("dialog")
        .label(kind.title())
        .size(Size::Fixed(page_w), Size::Fixed(page_h))
        .fill(canvas())
        .border(frame_divider(), 1.0)
        .radius_corners([0.0, 0.0, 0.0, 0.0])
        .clip()
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(viewport);
    Some(
        surface
            .absolute(widths.rail + widths.sidebar, APP_HEADER_H)
            .layer(1),
    )
}

fn page_header(state: &State, kind: PageKind, page_w: f32) -> El {
    let close_key = format!("page.close.{}", kind.key());
    let hovered = is_hovered(state, &close_key);
    let subtitle_budget = (page_w - 130.0 - 190.0).clamp(0.0, 520.0);
    let subtitle = if subtitle_budget >= 80.0 {
        crate::view::text::fit_text(kind.subtitle(), FS_SMALL, subtitle_budget, false)
    } else {
        String::new()
    };
    let close = row()
        .button(
            close_key.clone(),
            tr_args("pages.close", &[("page", Arg::Str(kind.title()))]),
        )
        .size(Size::Fixed(28.0), Size::Fixed(28.0))
        .radius(RADIUS_MD)
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .center()
        .on_press(|s: &mut State| s.close_open_page())
        .child(El::icon(
            icons::svg(AppIcon::Close),
            14.0,
            if hovered { fg_text() } else { muted() },
        ));
    let mut header = row()
        .key(format!("page.header.{}", kind.key()))
        .size(Size::Fixed(page_w), Size::Fixed(PAGE_HEADER_H))
        .fill(sidebar_surface())
        .padding(edges(18.0, 0.0, 18.0, 0.0))
        .gap(10.0)
        .align(Align::Center)
        .child(close)
        .child(fixed_label_semibold(kind.title(), 17.0, fg_text(), 24.0));
    if !subtitle.is_empty() {
        header = header.child(fixed_label(&subtitle, FS_SMALL, muted(), 18.0));
    }
    header
        .child(spacer())
        .child(fixed_label(&tr("pages.esc_closes"), 11.0, dim(), 16.0))
}

/// Small pill button used by the page toolbars.
pub(super) fn pill_button(state: &State, label: &str, key: &str, width: f32, active: bool) -> El {
    let hovered = is_hovered(state, key);
    let shown = crate::view::text::fit_text(label, FS_SMALL, (width - 16.0).max(24.0), false);
    let color = if active || hovered {
        fg_text()
    } else {
        muted()
    };
    let mut el = row()
        .button(key.to_owned(), label.to_owned())
        .size(Size::Fixed(width.max(32.0)), Size::Fixed(26.0))
        .fill(if active {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .border(
            if active {
                Color::TRANSPARENT
            } else {
                divider()
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .center()
        .child(fixed_label_medium(&shown, FS_SMALL, color, 17.0));
    if active {
        el = el.fill(t().accent);
    }
    el
}

/// Thin horizontal bar used by the page charts (no gradients, plain rounded rects).
pub(super) fn bar(fill_w: f32, height: f32, color: Color) -> El {
    row()
        .size(Size::Fixed(fill_w.max(0.0)), Size::Fixed(height))
        .fill(color)
        .radius(2.0)
}
