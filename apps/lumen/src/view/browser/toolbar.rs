//! The address row, its suggestions and buttons.

use super::*;
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_HOVER_STRONG, ALPHA_ROW_HOVER, CONTROL, CONTROL_COMPACT, CONTROL_LARGE,
    FS_BODY, FS_CAPTION, FS_SMALL, ICON_MD, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, SPACE_MD, SPACE_SM,
    SPACE_XS, accent, dim, edges, green, muted, red, yellow,
};

/// Right-click menu of the reload button: normal, hard and cache-clearing reload.
pub(super) fn browser_reload_menu(state: &State, width: f32, height: f32) -> El {
    let menu_w = 236.0;
    let mut menu = col()
        .key("browser.reload.menu")
        .role("menu")
        .label(tr("terminal_browser.reload.menu"))
        .size(
            Size::Fixed(menu_w),
            Size::Fixed(3.0 * CONTROL_COMPACT + 2.0 * SPACE_SM),
        )
        .absolute(64.0, HEADER_H + ADDRESS_H - 4.0)
        .fill(over(t().surface_side, canvas()))
        .border(over(t().border, canvas()), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(SPACE_SM))
        .gap(0.0);
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.reload.normal",
        &tr("terminal_browser.reload.normal"),
        "",
        |s: &mut State| s.browser_reload_soft(),
    );
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.reload.hard",
        &tr("terminal_browser.reload.hard"),
        "",
        |s: &mut State| s.browser_reload_hard(),
    );
    browser_menu_item(
        state,
        &mut menu,
        menu_w,
        "browser.reload.clear",
        &tr("terminal_browser.reload.clear"),
        "",
        |s: &mut State| s.browser_reload_clear_cache(),
    );
    col()
        .key("browser.reload.layer")
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .child(
            row()
                .key("browser.reload.scrim")
                .role("button")
                .label(tr("shell.popovers.close_menu"))
                .size(Size::Fixed(width), Size::Fixed(height))
                .absolute(0.0, 0.0)
                .on_press(|s: &mut State| s.browser_reload_menu_close()),
        )
        .child(menu)
}

/// History and bookmark matches under the address field while it is being edited.
pub(super) fn browser_suggestions(
    state: &State,
    suggestions: &[crate::state::AddressSuggestion],
    panel_w: f32,
) -> El {
    let menu_w = (panel_w - 96.0 - 120.0).clamp(180.0, 640.0);
    let row_h = 32.0;
    let inner = menu_w - 12.0;
    let mut menu = col()
        .key("browser.suggest")
        .role("listbox")
        .label(tr("terminal_browser.address.suggestions"))
        .size(
            Size::Fixed(menu_w),
            Size::Fixed(row_h * suggestions.len() as f32 + 12.0 + 2.0),
        )
        .absolute(96.0, HEADER_H + ADDRESS_H - 4.0)
        .fill(over(t().surface_side, canvas()))
        .border(over(t().border, canvas()), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(SPACE_SM))
        .gap(0.0);
    for (index, entry) in suggestions.iter().enumerate() {
        let key = format!("browser.suggest.{index}");
        let url = entry.url.clone();
        let title_w = ((inner - 16.0 - 13.0 - 12.0) * 0.4).floor();
        let url_w = inner - 16.0 - 13.0 - 12.0 - title_w;
        let title = if entry.title.is_empty() {
            fit_text(&entry.url, FS_SMALL, title_w, false)
        } else {
            fit_text(&entry.title, FS_SMALL, title_w, false)
        };
        menu = menu.child(
            row()
                .key(key.clone())
                .role("option")
                .control()
                .label(entry.url.clone())
                .focusable(true)
                .size(Size::Fixed(inner), Size::Fixed(row_h))
                .radius(RADIUS_SM)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .fill(if is_hovered(state, &key) {
                    fg_u8(ALPHA_ROW_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| s.browser_navigate_to(&url))
                .child(El::icon(
                    icons::svg(if entry.bookmark {
                        AppIcon::Pin
                    } else {
                        AppIcon::Globe
                    }),
                    ICON_MD,
                    muted(),
                ))
                .child(
                    El::text(title, FS_SMALL, fg_text())
                        .size(Size::Fixed(title_w), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    El::text(
                        fit_middle(&entry.url, FS_CAPTION, url_w),
                        FS_CAPTION,
                        muted(),
                    )
                    .size(Size::Fixed(url_w), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    menu
}

pub(super) fn status_color(state: &State) -> Color {
    match &state.browser().status {
        lumen_integrations::browser::BrowserStatus::Connected { .. } => green(),
        lumen_integrations::browser::BrowserStatus::Recovered { .. } => yellow(),
        lumen_integrations::browser::BrowserStatus::Disconnected { .. } => red(),
        lumen_integrations::browser::BrowserStatus::Unavailable { .. } => dim(),
    }
}

pub(super) fn browser_address_row(state: &State, panel_w: f32) -> El {
    let ui = state.browser();
    let back_color = if ui.page.can_back { muted() } else { dim() };
    let forward_color = if ui.page.can_forward { muted() } else { dim() };
    let input_fill = over(t().wash, canvas());
    // Everything on the row except the address text; the status dot adds itself and a gap.
    let chrome = if matches!(
        ui.status,
        lumen_integrations::browser::BrowserStatus::Connected { .. }
    ) {
        284.0
    } else {
        304.0
    };
    let address_shown = if state.browser_address_focused() {
        ui.address.clone()
    } else {
        fit_text(&ui.address, FS_BODY, (panel_w - chrome).max(24.0), false)
    };
    let input = El::text_input("browser.address", address_shown, FS_BODY, fg_text())
        .placeholder(tr("terminal_browser.address.placeholder"))
        .fill(Color::TRANSPARENT)
        .border(Color::TRANSPARENT, 0.0)
        .padding(Edges::xy(0.0, 0.0))
        .on_input(|s: &mut State, text: &str| s.browser_set_address(text))
        .on_submit(|s: &mut State, text: &str| s.browser_submit_address(text));
    let menu_open = ui.menu_open;
    row()
        .key("browser.address.row")
        .size(Size::Grow(1.0), Size::Fixed(ADDRESS_H))
        .fill(canvas())
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(toolbar_toggle(
            state,
            AppIcon::SidebarToggle,
            "browser.pages.toggle",
            &tr("shell_ux.browser.pages"),
            !state.pane_prefs().browser_pages_hidden,
            State::browser_toggle_pages,
        ))
        .child(
            toolbar_button(
                state,
                AppIcon::ArrowLeft,
                "browser.back",
                &tr("browser.back"),
                back_color,
            )
            .on_press(|s: &mut State| s.browser_back()),
        )
        .child(
            toolbar_button(
                state,
                AppIcon::ArrowRight,
                "browser.forward",
                &tr("browser.forward"),
                forward_color,
            )
            .on_press(|s: &mut State| s.browser_forward()),
        )
        .child(
            toolbar_button(
                state,
                if ui.page.loading {
                    AppIcon::Close
                } else {
                    AppIcon::Refresh
                },
                "browser.reload_stop",
                &lumen_i18n::tr_source(ui.primary_load_label()),
                muted(),
            )
            .on_press(|s: &mut State| s.browser_toggle_load()),
        )
        // The pill sits 8px from the controls, twice the row's gap: an empty child adds one gap.
        .child(spacer().size(Size::Fixed(0.0), Size::Fixed(1.0)))
        .child(
            row()
                .key("browser.address.pill")
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_LARGE))
                .fill(input_fill)
                // The outline appears while the field has focus.
                .border(
                    if state.browser_address_focused() {
                        over(t().border, input_fill)
                    } else {
                        Color::TRANSPARENT
                    },
                    1.0,
                )
                .radius(RADIUS_MD)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(El::icon(icons::svg(AppIcon::Globe), ICON_MD, muted()))
                .child(input.size(Size::Grow(1.0), Size::Fixed(CONTROL))),
        )
        .child(spacer().size(Size::Fixed(0.0), Size::Fixed(1.0)))
        .child(browser_bookmark_button(state))
        .child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                "browser.menu.open",
                &tr("browser.menu.title"),
                icons::svg(AppIcon::Ellipsis),
            )
            .icon_size(ICON_MD)
            .ink(if menu_open || is_hovered(state, "browser.menu.open") {
                fg_text()
            } else {
                muted()
            })
            .fill(if menu_open || is_hovered(state, "browser.menu.open") {
                fg_u8(ALPHA_HOVER_STRONG)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD),
            |s: &mut State| s.browser_toggle_menu(),
        ))
        .child(toolbar_toggle(
            state,
            AppIcon::Pencil,
            "browser.design",
            &tr("shell_ux.design.button"),
            ui.pick == Some(PickMode::Annotate) || ui.design.is_some(),
            |s: &mut State| s.browser_toggle_design(),
        ))
        .child(toolbar_toggle(
            state,
            AppIcon::CodeXml,
            "browser.devtools.toggle",
            &tr("shell_ux.browser.devtools"),
            state.pane_prefs().browser_devtools,
            State::browser_toggle_devtools,
        ))
        // A dot only when there is something to say: not connected.
        .then_if(
            !matches!(
                ui.status,
                lumen_integrations::browser::BrowserStatus::Connected { .. }
            ),
            |el| {
                el.child(
                    row()
                        .key("browser.header.status")
                        .role("status")
                        .label(crate::state::browser_status_text(&ui.status))
                        .size(Size::Fixed(16.0), Size::Fixed(CONTROL_COMPACT))
                        .center()
                        .child(dot(status_color(state))),
                )
            },
        )
}

/// A toolbar button that stays filled while what it controls is on.
pub(super) fn toolbar_toggle(
    state: &State,
    icon: AppIcon,
    key: &str,
    label: &str,
    on: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let color = if on { fg_text() } else { muted() };
    let button = toolbar_button(state, icon, key, label, color)
        .checked(on)
        .on_press(press);
    if on {
        button.fill(fg_u8(ALPHA_HOVER_STRONG))
    } else {
        button
    }
}

/// Toolbar icon: `icon-xs` 24x24, radius md, 14px glyph; muted at rest, 8% foreground wash
/// and full foreground on hover (`muted-field-icon`).
pub(super) fn toolbar_button(
    state: &State,
    icon: AppIcon,
    key: &str,
    label: &str,
    color: Color,
) -> El {
    use crate::view::widgets::controls::{IconButtonSpec, icon_button};
    // A disabled tool keeps its dim glyph under the pointer.
    let lit = if color == dim() { color } else { fg_text() };
    let spec = IconButtonSpec::new(key, label, icons::svg(icon))
        .icon_size(ICON_MD)
        .ink(lit)
        .rest_ink(color);
    icon_button(state, spec, |_: &mut State| {})
}

/// Star toggle in the address row: saves or removes the current page.
pub(super) fn browser_bookmark_button(state: &State) -> El {
    let ui = state.browser();
    let saved = ui.current_url().is_some_and(|url| ui.is_bookmarked(url));
    let key = "browser.bookmark";
    let hovered = is_hovered(state, key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            key,
            &if saved {
                tr("browser.bookmark.remove")
            } else {
                tr("browser.bookmark.add")
            },
            icons::svg(if saved {
                AppIcon::StarFilled
            } else {
                AppIcon::Star
            }),
        )
        .icon_size(ICON_MD)
        .ink(if saved { accent() } else { muted() })
        .fill(if saved {
            fg_u8(ALPHA_HOVER)
        } else if hovered {
            fg_u8(ALPHA_ROW_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD),
        |s: &mut State| s.browser_toggle_bookmark(),
    )
}

/// One compact library-drawer toggle in the tab list header.
pub(super) fn browser_lib_button(
    state: &State,
    key: &str,
    glyph: AppIcon,
    label: &str,
    active: bool,
) -> El {
    let hovered = is_hovered(state, key);
    let key_owned = key.to_owned();
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(key, label, icons::svg(glyph))
            .icon_size(ICON_MD)
            .ink(if active { fg_text() } else { muted() })
            .fill(if active {
                fg_u8(ALPHA_HOVER)
            } else if hovered {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM),
        move |s: &mut State| match key_owned.as_str() {
            "browser.tabs.history" => s.browser_history_open(),
            "browser.tabs.bookmarks" => s.browser_bookmarks_open(),
            _ => s.browser_downloads_open(),
        },
    )
    .border(if active { accent() } else { Color::TRANSPARENT }, 1.0)
}
