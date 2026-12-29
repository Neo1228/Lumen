//! Bookmarks, history and downloads.

use super::*;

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
        .fill(t().sidebar)
        .border(over(t().border, canvas()), 1.0)
        .radius(RADIUS_MD)
        .clip()
        .gap(0.0)
        .on_press(|_s: &mut State| {})
        .child(
            row()
                .size(Size::Fixed(w), Size::Fixed(36.0))
                .padding(edges(10.0, 0.0, 6.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(El::icon(icons::svg(glyph), ICON_SM, muted()))
                .child(
                    El::text(title, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(16.0)),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::Close,
                        "browser.overlay.close",
                        &tr("browser.drawer.close"),
                        12.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.browser_close_overlay()),
                ),
        )
        .child(hairline(divider(), 1.0));
    let mut body = col()
        .key("browser.overlay.body")
        .size(Size::Fixed(w), Size::Fixed((h - 37.0).max(0.0)))
        .fill(t().sidebar)
        .padding(edges(10.0, 8.0, 10.0, 8.0))
        .gap(4.0)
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
            .padding(edges(8.0, 0.0, 8.0, 0.0))
            .size(Size::Grow(1.0), Size::Fixed(28.0))
            .on_input(|s: &mut State, text: &str| s.browser_history_set_query(text));
            body = body.child(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(28.0))
                    .child(field),
            );
            let rows = ui.filtered_history();
            if rows.is_empty() {
                body = body.child(empty_drawer_row(inner_w, &tr("browser.history.empty")));
            }
            let cap = (((h - 37.0 - 16.0 - 28.0 - 8.0) / 36.0).floor().max(1.0) as usize).min(12);
            for (index, entry) in rows.iter().take(cap).enumerate() {
                let title = if entry.title.trim().is_empty() {
                    entry.url.as_str()
                } else {
                    entry.title.as_str()
                };
                let url = entry.url.clone();
                let shown = fit_text(title, FS_SMALL, (inner_w - 8.0).max(60.0), false);
                let href = fit_text(&entry.url, FS_TINY, (inner_w - 8.0).max(60.0), false);
                body = body.child(
                    crate::view::widgets::press::Pressable::new(
                        format!("browser.history.row.{index}"),
                        tr_args("browser.row.open", &[("name", Arg::Str(&shown))]),
                    )
                    .rest(
                        if is_hovered(state, &format!("browser.history.row.{index}")) {
                            fg_u8(ALPHA_ROW_HOVER)
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .build(
                        col()
                            .size(Size::Fixed(inner_w), Size::Fixed(36.0))
                            .padding(Edges::xy(6.0, 2.0))
                            .radius(RADIUS_XS)
                            .child(
                                El::text(shown, FS_SMALL, fg_text())
                                    .size(Size::Fixed(inner_w - 8.0), Size::Fixed(16.0)),
                            )
                            .child(
                                El::text(href, FS_TINY, muted())
                                    .size(Size::Fixed(inner_w - 8.0), Size::Fixed(15.0)),
                            ),
                        move |s: &mut State| s.browser_navigate_to(&url),
                    ),
                );
            }
        }
        BrowserOverlay::Bookmarks => {
            if ui.bookmarks.is_empty() {
                body = body.child(empty_drawer_row(inner_w, &tr("browser.bookmarks.empty")));
            }
            let cap = (((h - 37.0 - 16.0 - 8.0) / 36.0).floor().max(1.0) as usize).min(12);
            for (index, bookmark) in ui.bookmarks.iter().take(cap).enumerate() {
                let title = if bookmark.title.trim().is_empty() {
                    bookmark.url.as_str()
                } else {
                    bookmark.title.as_str()
                };
                let shown = fit_text(title, FS_SMALL, (inner_w - 38.0).max(60.0), false);
                let href = fit_text(&bookmark.url, FS_TINY, (inner_w - 38.0).max(60.0), false);
                body = body.child(
                    row()
                        .size(Size::Fixed(inner_w), Size::Fixed(36.0))
                        .gap(4.0)
                        .align(Align::Center)
                        .child(
                            crate::view::widgets::press::Pressable::new(
                                format!("browser.bookmarks.row.{index}"),
                                tr_args("browser.row.open", &[("name", Arg::Str(&shown))]),
                            )
                            .rest(
                                if is_hovered(state, &format!("browser.bookmarks.row.{index}")) {
                                    fg_u8(ALPHA_ROW_HOVER)
                                } else {
                                    Color::TRANSPARENT
                                },
                            )
                            .build(
                                col()
                                    .size(
                                        Size::Fixed((inner_w - 28.0).max(60.0)),
                                        Size::Fixed(36.0),
                                    )
                                    .padding(Edges::xy(6.0, 2.0))
                                    .radius(RADIUS_XS)
                                    .child(El::text(shown, FS_SMALL, fg_text()).size(
                                        Size::Fixed((inner_w - 40.0).max(50.0)),
                                        Size::Fixed(16.0),
                                    ))
                                    .child(El::text(href, FS_TINY, muted()).size(
                                        Size::Fixed((inner_w - 40.0).max(50.0)),
                                        Size::Fixed(15.0),
                                    )),
                                move |s: &mut State| s.browser_bookmark_open(index),
                            ),
                        )
                        .child(
                            icon_button(
                                state,
                                AppIcon::Close,
                                &format!("browser.bookmarks.remove.{index}"),
                                &tr("browser.bookmark.remove"),
                                10.0,
                                muted(),
                            )
                            .on_press(move |s: &mut State| s.browser_bookmark_remove(index)),
                        ),
                );
            }
        }
        BrowserOverlay::Downloads => {
            if ui.downloads.is_empty() {
                body = body.child(empty_drawer_row(inner_w, &tr("browser.downloads.empty")));
            }
            let cap = (((h - 37.0 - 16.0 - 36.0 - 8.0) / 36.0).floor().max(1.0) as usize).min(12);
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
                    .size(Size::Fixed(inner_w), Size::Fixed(36.0))
                    .padding(Edges::xy(6.0, 2.0))
                    .gap(6.0)
                    .align(Align::Center)
                    .child(
                        col()
                            .size(Size::Fixed(text_w), Size::Fixed(32.0))
                            .child(
                                El::text(
                                    fit_text(&label, FS_SMALL, text_w, false),
                                    FS_SMALL,
                                    fg_text(),
                                )
                                .size(Size::Fixed(text_w), Size::Fixed(16.0)),
                            )
                            .child(
                                El::text(detail, FS_TINY, muted())
                                    .size(Size::Fixed(text_w), Size::Fixed(15.0)),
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
                        .size(Size::Fixed(inner_w), Size::Fixed(28.0))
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

/// Centered message row for an empty library drawer.
pub(super) fn empty_drawer_row(width: f32, message: &str) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(40.0))
        .padding(Edges::xy(6.0, 0.0))
        .align(Align::Center)
        .child(El::text(
            fit_text(message, FS_CAPTION, (width - 12.0).max(60.0), false),
            FS_CAPTION,
            muted(),
        ))
}
