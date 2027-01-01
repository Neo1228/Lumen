//! The browser tab strip.

use super::*;
use crate::theme_tokens::{HAIRLINE, SPACE_XS};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_ROW_HOVER, CONTROL_COMPACT, CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_SM,
    LINE_H_SMALL, RADIUS_SM, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, edges, fg_body, muted,
};
use crate::view::widgets::inline_empty;

pub(super) fn browser_tabs(state: &State, body_h: f32) -> El {
    let ui = state.browser();
    let mut tabs = col()
        .key("browser.tabs")
        .role("group")
        .label(tr("browser.open_pages"))
        .size(Size::Fixed(TABS_W), Size::Fixed(body_h))
        .fill(t().surface_side)
        .clip()
        .gap(0.0);
    let header = row()
        .key("browser.tabs.header")
        .size(Size::Fixed(TABS_W), Size::Fixed(CONTROL_LARGE))
        .padding(edges(SPACE_LG, 0.0, SPACE_MD, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(
            El::text(
                tr_args("browser.pages_count", &[("n", Arg::Usize(ui.tabs.len()))]),
                FS_SMALL,
                muted(),
            )
            .medium()
            .fit_content()
            .height(Size::Fixed(16.0)),
        )
        .child(spacer())
        .child(browser_lib_button(
            state,
            "browser.tabs.history",
            AppIcon::History,
            &tr("browser.menu.history"),
            ui.overlay == BrowserOverlay::History,
        ))
        .child(browser_lib_button(
            state,
            "browser.tabs.bookmarks",
            AppIcon::Star,
            &tr("browser.menu.bookmarks"),
            ui.overlay == BrowserOverlay::Bookmarks,
        ))
        .child(browser_lib_button(
            state,
            "browser.tabs.downloads",
            AppIcon::ArrowDown,
            &tr("browser.menu.downloads"),
            ui.overlay == BrowserOverlay::Downloads,
        ));
    tabs = tabs.child(header);
    if ui.tabs.is_empty() {
        return tabs.child(inline_empty(&tr("browser.no_open_pages"), "", TABS_W));
    }
    let row_h = 44.0_f32;
    let max_rows = (((body_h - 32.0 - 8.0) / row_h).floor() as usize).max(1);
    let start = ui.tabs.len().saturating_sub(max_rows);
    for (offset, target) in ui.tabs.iter().skip(start).enumerate() {
        let index = start + offset;
        let active = ui.active_tab.as_deref() == Some(target.id.as_str());
        let key = format!("browser.tab.{index}");
        let hovered = is_hovered(state, &key);
        let title = if target.title.trim().is_empty() {
            target.url.as_str()
        } else {
            target.title.as_str()
        };
        let new_tab = tr("browser.new_tab");
        let title = if title.trim().is_empty() {
            new_tab.as_str()
        } else {
            title
        };
        let title = fit_text(title, FS_SMALL, TABS_W - 24.0 - 48.0, active);
        let url = fit_middle(&target.url, FS_CAPTION, TABS_W - 24.0);
        let id = target.id.clone();
        let close_id = target.id.clone();
        let close_key = format!("browser.tab.close.{index}");
        let close_hovered = is_hovered(state, &close_key);
        let letter = ui.favicon_letter_for(&target.title, &target.url);
        tabs = tabs.child(
            crate::view::widgets::press::Pressable::new(
                key,
                tr_args("browser.switch_page", &[("title", Arg::Str(&title))]),
            )
            .rest(if active {
                fg_u8(ALPHA_HOVER)
            } else if hovered {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                col()
                    .size(Size::Fixed(TABS_W), Size::Fixed(row_h))
                    .justify(Justify::Center)
                    .padding(edges(SPACE_LG, SPACE_2XS, SPACE_LG, SPACE_2XS))
                    .gap(HAIRLINE)
                    .child(
                        row()
                            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                            .gap(SPACE_XS)
                            .align(Align::Center)
                            .child(favicon_tile(&letter, 16.0))
                            .child(
                                El::text(
                                    title,
                                    FS_SMALL,
                                    if active { fg_text() } else { fg_body() },
                                )
                                .medium()
                                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                            )
                            .child(crate::view::widgets::controls::icon_button(
                                state,
                                IconButtonSpec::new(
                                    &close_key,
                                    &tr("terminal_browser.tab.close"),
                                    icons::svg(AppIcon::Close),
                                )
                                .icon_size(ICON_SM)
                                .ink(muted())
                                .fill(if close_hovered {
                                    fg_u8(ALPHA_HOVER)
                                } else {
                                    Color::TRANSPARENT
                                })
                                .radius(RADIUS_SM),
                                move |s: &mut State| s.browser_close_tab(&close_id),
                            )),
                    )
                    .child(
                        El::text(url, FS_CAPTION, muted())
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                    ),
                move |s: &mut State| s.browser_select_tab(&id),
            ),
        );
    }
    tabs
}
