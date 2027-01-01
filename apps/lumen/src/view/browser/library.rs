//! Bookmarks, history and downloads.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_SM, LINE_H_SMALL, RADIUS_MD, SPACE_MD,
    SPACE_SM, SPACE_XS, edges, muted,
};
use crate::view::widgets::inline_empty;
use crate::view::widgets::list_row::ListRow;

/// Library drawer over the page viewport: history, bookmarks or downloads.
pub(super) fn browser_library_overlay(state: &State, x: f32, y: f32, w: f32, h: f32) -> Option<El> {
    let ui = state.browser();
    if ui.overlay == BrowserOverlay::None {
        return None;
    }
    if w < 120.0 || h < 80.0 {
        return None;
    }
    let inner_w = (w - 24.0).max(80.0);
    let (title, glyph) = match ui.overlay {
        BrowserOverlay::History => (tr("browser.menu.history"), AppIcon::History),
        BrowserOverlay::Bookmarks => (tr("browser.menu.bookmarks"), AppIcon::Star),
        BrowserOverlay::Downloads => (tr("browser.menu.downloads"), AppIcon::ArrowDown),
        BrowserOverlay::None => return None,
    };
    let mut panel = col()
        .key("browser.overlay.panel")
        .role("dialog")
        .label(title.clone())
        .size(Size::Fixed(w), Size::Fixed(h))
        .absolute(x, y)
        .fill(t().surface_side)
        .border(over(t().border, canvas()), 1.0)
        .radius(RADIUS_MD)
        .clip()
        .gap(0.0)
        .on_press(|_s: &mut State| {})
        .child(
            row()
                .size(Size::Fixed(w), Size::Fixed(CONTROL_LARGE))
                .padding(edges(SPACE_MD, 0.0, SPACE_SM, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(El::icon(icons::svg(glyph), ICON_SM, muted()))
                .child(
                    El::text(title, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::Close,
                        "browser.overlay.close",
                        &tr("browser.drawer.close"),
                        ICON_SM,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.browser_close_overlay()),
                ),
        )
        .child(hairline(divider(), 1.0));
    let mut body = col()
        .key("browser.overlay.body")
        .size(
            Size::Fixed(w),
            Size::Fixed((h - CONTROL_LARGE - 1.0).max(0.0)),
        )
        .fill(t().surface_side)
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, SPACE_MD))
        .gap(SPACE_XS)
        .clip();
    match ui.overlay {
        BrowserOverlay::History => {
            let field = El::text_input(
                "browser.history.query",
                ui.history_query.clone(),
                FS_SMALL,
                fg_text(),
            )
            .placeholder(tr("browser.history.search"))
            .fill(crate::view::settings::fields::control_fill())
            .border(crate::view::theme::control_border(), 1.0)
            .radius(RADIUS_MD)
            .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
            .size(Size::Grow(1.0), Size::Fixed(CONTROL))
            .on_input(|s: &mut State, text: &str| s.browser_history_set_query(text));
            body = body.child(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(CONTROL))
                    .child(field),
            );
            let rows = ui.filtered_history();
            if rows.is_empty() {
                body = body.child(inline_empty(&tr("browser.history.empty"), "", inner_w));
            }
            let cap = (((h - CONTROL_LARGE - 1.0 - 16.0 - 28.0 - 8.0) / (ROW_DETAIL_H + SPACE_XS))
                .floor()
                .max(1.0) as usize)
                .min(12);
            for (index, entry) in rows.iter().take(cap).enumerate() {
                let title = if entry.title.trim().is_empty() {
                    entry.url.as_str()
                } else {
                    entry.title.as_str()
                };
                let url = entry.url.clone();
                let key = format!("browser.history.row.{index}");
                let label = tr_args("browser.row.open", &[("name", Arg::Str(title))]);
                body = body.child(
                    ListRow::new(key, title, inner_w)
                        .detail(&entry.url)
                        .access_label(&label)
                        .height(ROW_DETAIL_H)
                        .build(state, move |s: &mut State| s.browser_navigate_to(&url)),
                );
            }
        }
        BrowserOverlay::Bookmarks => {
            if ui.bookmarks.is_empty() {
                body = body.child(inline_empty(&tr("browser.bookmarks.empty"), "", inner_w));
            }
            let cap = (((h - CONTROL_LARGE - 1.0 - 16.0 - 8.0) / (ROW_DETAIL_H + SPACE_XS))
                .floor()
                .max(1.0) as usize)
                .min(12);
            for (index, bookmark) in ui.bookmarks.iter().take(cap).enumerate() {
                let title = if bookmark.title.trim().is_empty() {
                    bookmark.url.as_str()
                } else {
                    bookmark.title.as_str()
                };
                let label = tr_args("browser.row.open", &[("name", Arg::Str(title))]);
                body = body.child(
                    row()
                        .size(Size::Fixed(inner_w), Size::Fixed(ROW_DETAIL_H))
                        .gap(SPACE_XS)
                        .align(Align::Center)
                        .child(
                            ListRow::new(
                                format!("browser.bookmarks.row.{index}"),
                                title,
                                (inner_w - 28.0).max(60.0),
                            )
                            .detail(&bookmark.url)
                            .access_label(&label)
                            .height(ROW_DETAIL_H)
                            .build(state, move |s: &mut State| s.browser_bookmark_open(index)),
                        )
                        .child(
                            icon_button(
                                state,
                                AppIcon::Close,
                                &format!("browser.bookmarks.remove.{index}"),
                                &tr("browser.bookmark.remove"),
                                ICON_SM,
                                muted(),
                            )
                            .on_press(move |s: &mut State| s.browser_bookmark_remove(index)),
                        ),
                );
            }
        }
        BrowserOverlay::Downloads => {
            if ui.downloads.is_empty() {
                body = body.child(inline_empty(&tr("browser.downloads.empty"), "", inner_w));
            }
            let cap = (((h - CONTROL_LARGE - 1.0 - 16.0 - 36.0 - 8.0) / (ROW_DETAIL_H + SPACE_XS))
                .floor()
                .max(1.0) as usize)
                .min(12);
            for (index, download) in ui.downloads.iter().rev().take(cap).enumerate() {
                let label = fit_text(
                    &crate::state::browser_download_text(download),
                    FS_SMALL,
                    (inner_w - 8.0).max(60.0),
                    false,
                );
                let detail =
                    if download.state == lumen_integrations::browser::DownloadState::InProgress {
                        match download.total_bytes.filter(|total| *total > 0) {
                            Some(total) => format!(
                                "{} / {}",
                                crate::view::text::format_bytes(download.received_bytes),
                                crate::view::text::format_bytes(total)
                            ),
                            None => crate::view::text::format_bytes(download.received_bytes),
                        }
                    } else {
                        crate::view::text::format_bytes(download.received_bytes)
                    };
                let done = download.state == lumen_integrations::browser::DownloadState::Completed;
                let show = tr("fixup.browser.show_in_folder");
                let show_w = if done {
                    (text_width_px(&show, FS_SMALL, true) + 20.0).min(inner_w / 2.0)
                } else {
                    0.0
                };
                let text_w = inner_w - 8.0 - show_w - if done { 6.0 } else { 0.0 };
                let mut line = row()
                    .key(format!("browser.downloads.row.{index}"))
                    .size(Size::Fixed(inner_w), Size::Fixed(ROW_DETAIL_H))
                    .padding(Edges::xy(SPACE_SM, 0.0))
                    .gap(SPACE_SM)
                    .align(Align::Center)
                    .child(
                        col()
                            .size(Size::Fixed(text_w), Size::Fixed(2.0 * LINE_H_SMALL))
                            .child(
                                El::text(
                                    fit_text(&label, FS_SMALL, text_w, false),
                                    FS_SMALL,
                                    fg_text(),
                                )
                                .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                            )
                            .child(
                                El::text(detail, FS_CAPTION, muted())
                                    .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                            ),
                    );
                if done {
                    let guid = download.guid.clone();
                    line = line.child(
                        small_button(
                            state,
                            &show,
                            &format!("browser.downloads.show.{index}"),
                            show_w,
                        )
                        .on_press(move |s: &mut State| s.browser_reveal_download(&guid)),
                    );
                }
                body = body.child(line);
            }
            if !ui.downloads.is_empty() {
                body = body.child(
                    row()
                        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL))
                        .align(Align::Center)
                        .child(
                            small_button(
                                state,
                                &tr("browser.dismiss"),
                                "browser.downloads.clear",
                                76.0,
                            )
                            .on_press(|s: &mut State| s.browser_dismiss_downloads()),
                        ),
                );
            }
        }
        BrowserOverlay::None => {}
    }
    panel = panel.child(body);
    Some(panel)
}
