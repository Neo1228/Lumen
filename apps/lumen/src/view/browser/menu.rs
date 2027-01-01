//! The browser menu.

use super::*;
use crate::view::theme::{
    ALPHA_ROW_HOVER, CONTROL_COMPACT, FS_CAPTION, FS_SMALL, LINE_H_SMALL, RADIUS_MD, RADIUS_SM,
    SPACE_MD, SPACE_SM, SPACE_XS, muted,
};

/// One row of the toolbar overflow menu.
pub(super) fn browser_menu_item(
    state: &State,
    menu: &mut El,
    menu_w: f32,
    key: &str,
    label: &str,
    hint: &str,
    press: fn(&mut State),
) {
    let hovered = is_hovered(state, key);
    let hint_w = if hint.is_empty() {
        0.0
    } else {
        text_width_px(hint, FS_CAPTION, false) + 8.0
    };
    let label_w = (menu_w - 28.0 - hint_w).max(60.0);
    let child = crate::view::widgets::press::Pressable::new(key, label)
        .rest(if hovered {
            fg_u8(ALPHA_ROW_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(menu_w - 12.0), Size::Fixed(CONTROL_COMPACT))
                .radius(RADIUS_SM)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(
                    El::text(
                        fit_text(label, FS_SMALL, label_w, false),
                        FS_SMALL,
                        fg_text(),
                    )
                    .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
                )
                .then_if(!hint.is_empty(), |row_el| {
                    row_el.child(
                        El::text(hint, FS_CAPTION, muted())
                            .size(Size::Fixed(hint_w), Size::Fixed(LINE_H_SMALL)),
                    )
                }),
            press,
        );
    *menu = std::mem::replace(menu, col()).child(child);
}

/// `menu` at `width`, as tall as its rows.
fn sized_to_content(menu: El, width: f32) -> El {
    let height = crate::view::dialog_scroll::content_height(&menu);
    menu.size_px(width, height)
}

/// Toolbar overflow menu anchored under the ellipsis button.
pub(super) fn browser_menu(state: &State, panel_x: f32, panel_y: f32, panel_w: f32) -> El {
    let menu_w = 236.0_f32.min((panel_w - 24.0).max(180.0));
    let row_h = CONTROL_COMPACT;
    let mut menu = col()
        .key("browser.menu")
        .role("menu")
        .label(tr("browser.menu.title"))
        .size_px(menu_w, 0.0)
        .absolute(
            panel_x + (panel_w - menu_w - 10.0).max(8.0),
            panel_y + HEADER_H + ADDRESS_H + 3.0,
        )
        .fill(t().surface_side)
        .border(over(t().border, canvas()), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_SM, SPACE_SM))
        .gap(SPACE_XS)
        .on_press(|_s: &mut State| {});
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.newtab",
        &tr("browser.new_tab"),
        "",
        |s| s.browser_new_tab(),
    );
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.find",
        &tr("browser.menu.find"),
        &super::super::overlays::shortcut("F"),
        |s| {
            s.browser_close_menu();
            s.browser_find_open();
        },
    );
    menu = menu.child(zoom_row(state, menu_w, row_h));
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.history",
        &tr("browser.menu.history"),
        "",
        |s| {
            s.browser_close_overlay();
            s.browser_history_open();
            s.browser_close_menu();
        },
    );
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.bookmarks",
        &tr("browser.menu.bookmarks"),
        "",
        |s| {
            s.browser_close_overlay();
            s.browser_bookmarks_open();
            s.browser_close_menu();
        },
    );
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.downloads",
        &tr("browser.menu.downloads"),
        "",
        |s| {
            s.browser_close_overlay();
            s.browser_downloads_open();
            s.browser_close_menu();
        },
    );
    menu = menu.child(hairline(divider(), 1.0));
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.reload",
        &tr("browser.menu.reload"),
        &super::super::overlays::shortcut("R"),
        |s| {
            s.browser_close_menu();
            s.browser_reload();
        },
    );
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.devtools",
        &tr("shell_ux.browser.devtools"),
        "",
        |s| {
            s.browser_close_menu();
            s.browser_toggle_devtools();
        },
    );
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.shot",
        &tr("browser.screenshot"),
        "",
        |s| {
            s.browser_close_menu();
            s.browser_screenshot();
        },
    );
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.copy_png",
        &tr("browser.copy_png"),
        "",
        |s| {
            s.browser_close_menu();
            s.browser_screenshot_clipboard();
        },
    );
    push_clear_items(state, &mut menu, menu_w);
    menu = menu.child(hairline(divider(), 1.0));
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.external",
        &tr("browser.menu.external"),
        "",
        |s| s.browser_open_external(),
    );
    menu = menu.child(hairline(divider(), 1.0));
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.menu.settings",
        &tr("browser.menu.settings"),
        "",
        |s| s.browser_open_settings(),
    );
    sized_to_content(menu, menu_w)
}

/// Minus, percent, plus and reset.
fn zoom_row(state: &State, menu_w: f32, row_h: f32) -> El {
    let ui = state.browser();
    // Zoom row: minus, percent, plus, reset.
    let zoom_key = "browser.menu.zoom";

    row()
        .key("browser.menu.zoomrow")
        .size(Size::Fixed(menu_w - 12.0), Size::Fixed(row_h))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(El::text(tr("browser.menu.zoom"), FS_SMALL, fg_text()).size(
            Size::Fixed((menu_w - 12.0 - 140.0).max(40.0)),
            Size::Fixed(LINE_H_SMALL),
        ))
        .child(
            crate::view::widgets::press::Pressable::new(
                "browser.menu.zoom.out",
                tr("settings.zoom_out"),
            )
            .rest(if is_hovered(state, "browser.menu.zoom.out") {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_SM)
                    .center()
                    .child(El::text("−", FS_SMALL, muted())),
                |s: &mut State| s.browser_zoom_step(-10),
            ),
        )
        .child(
            El::text(format!("{}%", ui.zoom), FS_SMALL, fg_text())
                .key("browser.menu.zoom.value")
                .size(Size::Fixed(44.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            crate::view::widgets::press::Pressable::new(
                "browser.menu.zoom.in",
                tr("settings.zoom_in"),
            )
            .rest(if is_hovered(state, "browser.menu.zoom.in") {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_SM)
                    .center()
                    .child(El::text("+", FS_SMALL, muted())),
                |s: &mut State| s.browser_zoom_step(10),
            ),
        )
        .child(
            crate::view::widgets::press::Pressable::new(
                "browser.menu.zoom.reset",
                tr("browser.menu.zoom_reset"),
            )
            .rest(if is_hovered(state, zoom_key) {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_SM)
                    .center()
                    .child(El::text("↺", FS_SMALL, muted())),
                |s: &mut State| s.browser_zoom_step(0),
            ),
        )
}

/// Forget cookies, storage or cache, each after a question.
fn push_clear_items(state: &State, menu: &mut El, menu_w: f32) {
    browser_menu_item(
        state,
        menu,
        menu_w,
        "browser.clear.cookies",
        &tr("browser.clear_cookies"),
        "",
        |s| {
            s.browser_ask_clear(BrowserClearKind::Cookies);
        },
    );
    browser_menu_item(
        state,
        menu,
        menu_w,
        "browser.clear.storage",
        &tr("browser.clear_storage"),
        "",
        |s| {
            s.browser_ask_clear(BrowserClearKind::Storage);
        },
    );
    browser_menu_item(
        state,
        menu,
        menu_w,
        "browser.clear.cache",
        &tr("browser.clear_cache"),
        "",
        |s| {
            s.browser_ask_clear(BrowserClearKind::Cache);
        },
    );
}
