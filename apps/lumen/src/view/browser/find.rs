//! Find in page and the main row.

use super::*;
use crate::theme_tokens::HAIRLINE;
use crate::view::theme::ICON_MD;
use crate::view::theme::{SPACE_MD, SPACE_LG, SPACE_XS};
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT};

pub(super) fn browser_find_row(state: &State, panel_w: f32) -> El {
    let ui = state.browser();
    let find_fill = over(t().wash, canvas());
    let find = El::text_input("browser.find", ui.find_query.clone(), FS_SMALL, fg_text())
        .placeholder(tr("browser.find_in_page"))
        .fill(find_fill)
        .border(over(t().border, find_fill), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .on_input(|s: &mut State, text: &str| s.browser_find_input(text))
        .on_submit(|s: &mut State, text: &str| s.browser_find_submit(text));
    let show_summary = panel_w >= 420.0;
    let summary = fit_text(
        &ui.find_summary(),
        FS_SMALL,
        if show_summary { 84.0 } else { 0.0 },
        false,
    );
    let controls_w = if show_summary { 84.0 } else { 0.0 };
    let non_field_n = if show_summary { 7.0 } else { 6.0 };
    let field_w =
        (panel_w - 20.0 - controls_w - 24.0 - 72.0 - 3.0 - 4.0 * non_field_n).clamp(80.0, 520.0);
    let mut row_el = row()
        .key("browser.find.row")
        .size(Size::Grow(1.0), Size::Fixed(FIND_H))
        .fill(canvas())
        .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(field_w), Size::Fixed(CONTROL_COMPACT))
                .align(Align::Center)
                .child(find),
        );
    if !summary.is_empty() {
        row_el = row_el.child(
            El::text(summary, FS_SMALL, muted())
                .key("browser.find.summary")
                .size(Size::Fixed(84.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    row_el
        .child(find_divider())
        .child(
            icon_button(
                state,
                AppIcon::ChevronUp,
                "browser.find.prev",
                &tr("browser.prev"),
                ICON_MD,
                muted(),
            )
            .on_press(|s: &mut State| s.browser_find_prev()),
        )
        .child(
            icon_button(
                state,
                AppIcon::ChevronDown,
                "browser.find.next",
                &tr("browser.next"),
                ICON_MD,
                muted(),
            )
            .on_press(|s: &mut State| s.browser_find_next()),
        )
        .child(find_divider())
        .child(
            icon_button(
                state,
                AppIcon::Close,
                "browser.find.close",
                &tr("browser.close_find"),
                ICON_MD,
                muted(),
            )
            .on_press(|s: &mut State| s.browser_find_close()),
        )
}

/// A 1px vertical rule separating control groups in the find row.
pub(super) fn find_divider() -> El {
    row()
        .size(Size::Fixed(1.0), Size::Fixed(LINE_H_SMALL))
        .fill(divider())
}

pub(super) fn browser_main_row(state: &State, width: f32, height: f32, page_label: &str) -> El {
    let (_, _, panel_w, panel_h) = state.browser_panel_rect(width, height);
    let find_extra = if state.browser().find_open {
        FIND_H + 1.0
    } else {
        0.0
    };
    let chrome = state.browser_chrome(width, height);
    let body_h = (panel_h - HEADER_H - ADDRESS_H - chrome.footer_h - 2.0 - find_extra).max(160.0);
    let page_w = (panel_w - chrome.tabs_w).max(240.0);
    let (_, _, viewport_w, viewport_h) = state.browser_viewport_rect(width, height);
    let mut page = col()
        .size(Size::Fixed(page_w), Size::Fixed(body_h))
        .clip()
        .child(browser_viewport(state, viewport_w, viewport_h, page_label));
    if chrome.logs_h > 0.0 {
        page =
            page.child(hairline(divider(), 1.0))
                .child(browser_logs(state, page_w, chrome.logs_h));
    }
    let mut main = row()
        .key("browser.main")
        // The sidebar's fill stays inside the card's 1px outline.
        .padding(edges(HAIRLINE, 0.0, 0.0, 0.0))
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .fill(canvas())
        .gap(0.0);
    if chrome.tabs_w > 0.0 {
        main = main
            .child(browser_tabs(state, body_h))
            .child(hairline_vertical(body_h));
    }
    main.child(page)
}

pub(super) fn hairline_vertical(height: f32) -> El {
    col()
        .size(Size::Fixed(1.0), Size::Fixed(height))
        .fill(divider())
}
