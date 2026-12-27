//! Embedded browser panel: address bar with back/forward/reload-or-stop,
//! per-page tab list, find in page, console/network logs, device presets,
//! clearing data and screenshots. The page itself is a live screenshot of the
//! workspace Chrome attached over CDP.

use crate::view::theme::{FS_LG, FS_MD, ICON_MD, ICON_SM, ICON_XL, ICON_XS, RADIUS_LG};
use crate::view::theme::{ICON_LG_PLUS, RADIUS_2XL, RADIUS_CHIP, RADIUS_PILL};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::icon_button;
use std::cell::RefCell;
use std::fmt::Write as _;
use std::sync::Arc;

use lumen_framework::Image;

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{BrowserClearKind, BrowserLogTab, BrowserOverlay, PickMode};
use crate::theme_tokens::fg_u8;
use crate::view::browser_design::{clear_confirm, design_card};
use crate::view::i18n::{tr, tr_args};
use crate::view::lift;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_HOVER_STRONG, ALPHA_ROW_HOVER, ALPHA_SOFT, FS_3XS, FS_BODY, FS_CAPTION,
    FS_LABEL, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, RADIUS_XS, accent, canvas, dim, divider,
    edges, fg_body, fg_text, green, muted, over, red, wash, yellow,
};
use crate::view::widgets::{ElExt, dot, hairline, is_hovered, overlay_root, small_button, spacer};
use lumen_integrations::browser::{LoadFailure, LoadFailureKind, PagePrompt, PagePromptKind};

/// Width of the open-pages list (the state layout reserves the same).
const TABS_W: f32 = 216.0;
const HEADER_H: f32 = 0.0;
const ADDRESS_H: f32 = 41.0;
const FIND_H: f32 = 38.0;
const LOG_ROW_H: f32 = 18.0;

/// Cached decode: buffer pointer, length, the PNG bytes and the decoded image.
type ShotCacheEntry = (usize, usize, Vec<u8>, Arc<Image>);

/// One decoded live frame, keyed by the frame sequence from the bridge.
struct FrameCacheEntry {
    seq: u64,
    image: Option<Arc<Image>>,
}

thread_local! {
    /// Decoded screenshot, with the PNG bytes it came from: the buffer pointer and
    /// length are only a fast pre-check, the bytes catch an in-place rewrite (a
    /// reused Vec of the same size) that would otherwise serve the old image.
    static SHOT_CACHE: RefCell<Option<ShotCacheEntry>> = const { RefCell::new(None) };
    /// Single decoded live frame; the bridge keeps at most one pending raw frame.
    static FRAME_CACHE: RefCell<Option<FrameCacheEntry>> = const { RefCell::new(None) };
}

fn decoded_screenshot(png: &[u8]) -> Option<Arc<Image>> {
    let ptr = png.as_ptr() as usize;
    let len = png.len();
    let cached = SHOT_CACHE.with(|cache| {
        let cache = cache.borrow();
        let (old_ptr, old_len, bytes, image) = cache.as_ref()?;
        (*old_ptr == ptr && *old_len == len && bytes.as_slice() == png).then(|| Arc::clone(image))
    });
    if let Some(image) = cached {
        return Some(image);
    }
    let image = lumen_framework::render::decode_png(png).ok()?;
    SHOT_CACHE.with(|cache| {
        *cache.borrow_mut() = Some((ptr, len, png.to_vec(), Arc::clone(&image)));
    });
    Some(image)
}

/// Decode the latest pending live frame, keeping one decoded image in memory.
fn decoded_live_frame(ui: &crate::state::BrowserUi) -> Option<Arc<Image>> {
    let (seq, bytes) = ui.live_frame()?;
    let cached = FRAME_CACHE.with(|cache| {
        cache
            .borrow()
            .as_ref()
            .filter(|entry| entry.seq == seq)
            .map(|entry| entry.image.clone())
    });
    if let Some(image) = cached {
        return image;
    }
    let image = lumen_framework::render::decode_png(&bytes).ok();
    FRAME_CACHE.with(|cache| {
        *cache.borrow_mut() = Some(FrameCacheEntry {
            seq,
            image: image.clone(),
        });
    });
    image
}

/// Middle-ellipsis a path or URL so both its start and its end stay visible.
fn fit_middle(text: &str, size: f32, max_w: f32) -> String {
    if text_width_px(text, size, false) <= max_w {
        return text.to_owned();
    }
    let ell_w = text_width_px("…", size, false);
    if max_w <= ell_w * 2.0 {
        return "…".to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut left = 0usize;
    let mut left_w = 0.0_f32;
    while left < chars.len() {
        let w = text_width_px(&chars[left].to_string(), size, false);
        if left_w + w > (max_w - ell_w) * 0.55 {
            break;
        }
        left_w += w;
        left += 1;
    }
    let mut right = chars.len();
    let mut right_w = 0.0_f32;
    while right > left {
        let w = text_width_px(&chars[right - 1].to_string(), size, false);
        if left_w + right_w + w + ell_w > max_w {
            break;
        }
        right_w += w;
        right -= 1;
    }
    let mut out: String = chars[..left].iter().collect();
    out.push('…');
    out.extend(chars[right..].iter());
    out
}

/// Small rounded letter tile standing in for a page favicon.
fn favicon_tile(letter: &str, size: f32) -> El {
    row()
        .size(Size::Fixed(size), Size::Fixed(size))
        .fill(over(t().border, canvas()))
        .border(divider(), 1.0)
        .radius(RADIUS_XS)
        .center()
        .child(
            El::text(
                letter,
                if size < 16.0 { FS_3XS } else { FS_TINY },
                fg_text(),
            )
            .fit_content(),
        )
}

/// The browser panel overlay, or `None` when the panel is closed.
pub(in crate::view) fn browser_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let ui = state.browser();
    if !state.browser_on_screen() {
        return None;
    }
    let (x, y, panel_w, panel_h) = state.browser_panel_rect(width, height);
    let (vx, vy, vw, vh) = state.browser_viewport_rect(width, height);
    let (ovx, ovy) = ((vx - x).max(0.0), (vy - y).max(0.0));
    let page_label = if ui.new_tab {
        tr("browser.new_tab")
    } else {
        // The state's fallback for a page without title or address is the English word.
        match ui.page_label() {
            label if label == "Browser" => tr("tab.browser"), // i18n-ignore
            label => label,
        }
    };
    let suggestions = if ui.menu_open || state.browser_reload_menu_open() {
        Vec::new()
    } else {
        state.browser_address_suggestions()
    };
    let dropdown_open = state.browser_reload_menu_open() || !suggestions.is_empty();
    let panel = col()
        .key("browser.panel")
        .role("region")
        .label(tr_args(
            "browser.panel_title",
            &[("page", Arg::Str(&page_label))],
        ))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(x, y)
        .fill(canvas())
        .clip()
        .gap(0.0)
        .on_press(|_s: &mut State| {})
        .child(browser_address_row(state, panel_w))
        .then_if(ui.find_open, |el| {
            el.child(hairline(divider(), 1.0))
                .child(browser_find_row(state, panel_w))
        })
        .child(hairline(divider(), 1.0))
        // While a dropdown is open the page area is left blank: the page list and the library
        // row draw their text above later siblings, so a menu over them would be unreadable.
        .child(if dropdown_open {
            col()
                .key("browser.main.blank")
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .fill(canvas())
        } else {
            browser_main_row(state, width, height, &page_label)
        })
        .then_if(state.pane_prefs().browser_devtools, |el| {
            el.child(hairline(divider(), 1.0))
                .child(browser_footer(state, panel_w))
        })
        // The menus are children of the clipped panel so they paint above its text.
        .then_if(state.browser_reload_menu_open(), |el| {
            el.child(browser_reload_menu(state, panel_w, panel_h))
        })
        .then_if(!suggestions.is_empty(), |el| {
            el.child(browser_suggestions(state, &suggestions, panel_w))
        });
    let mut root = overlay_root(width, height)
        .key("browser.overlay")
        .child(panel);
    let ov_x = x + ovx + 12.0;
    let ov_y = y + ovy + 12.0;
    let ov_w = (vw - 24.0).min((width - ov_x - 12.0).max(80.0));
    let ov_h = (vh - 24.0).min((height - ov_y - 12.0).max(80.0));
    if let Some(panel_overlay) =
        browser_library_overlay(state, ov_x, ov_y, ov_w.max(0.0), ov_h.max(0.0))
    {
        root = root.child(panel_overlay);
    }
    if ui.menu_open {
        root = root.child(browser_menu(state, x, y, panel_w));
    }
    if let Some(pick) = ui.design.as_ref() {
        root = root.child(design_card(state, pick, (x, y, panel_w, panel_h)).raise(lift::PANEL));
    }
    if let Some(kind) = ui.clear_confirm {
        root = root.child(clear_confirm(state, kind, width, height).raise(lift::DIALOG));
    }
    Some(root)
}

/// Right-click menu of the reload button: normal, hard and cache-clearing reload.
fn browser_reload_menu(state: &State, width: f32, height: f32) -> El {
    let menu_w = 236.0;
    let mut menu = col()
        .key("browser.reload.menu")
        .role("menu")
        .label(tr("terminal_browser.reload.menu"))
        .size(Size::Fixed(menu_w), Size::Fixed(3.0 * 26.0 + 12.0 + 2.0))
        .absolute(64.0, HEADER_H + ADDRESS_H - 4.0)
        .fill(over(t().sidebar, canvas()))
        .border(over(t().border, canvas()), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(6.0))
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
fn browser_suggestions(
    state: &State,
    suggestions: &[crate::state::terminal_browser_parts::AddressSuggestion],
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
        .fill(over(t().sidebar, canvas()))
        .border(over(t().border, canvas()), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(6.0))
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
                .label(entry.url.clone())
                .focusable(true)
                .size(Size::Fixed(inner), Size::Fixed(row_h))
                .radius(RADIUS_SM)
                .padding(Edges::xy(8.0, 0.0))
                .gap(6.0)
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
                        .size(Size::Fixed(title_w), Size::Fixed(16.0)),
                )
                .child(
                    El::text(fit_middle(&entry.url, FS_TINY, url_w), FS_TINY, muted())
                        .size(Size::Fixed(url_w), Size::Fixed(16.0)),
                ),
        );
    }
    menu
}

fn status_color(state: &State) -> Color {
    match &state.browser().status {
        lumen_integrations::browser::BrowserStatus::Connected { .. } => green(),
        lumen_integrations::browser::BrowserStatus::Recovered { .. } => yellow(),
        lumen_integrations::browser::BrowserStatus::Disconnected { .. } => red(),
        lumen_integrations::browser::BrowserStatus::Unavailable { .. } => dim(),
    }
}

fn browser_address_row(state: &State, panel_w: f32) -> El {
    let ui = state.browser();
    let back_color = if ui.page.can_back { muted() } else { dim() };
    let forward_color = if ui.page.can_forward { muted() } else { dim() };
    let input_fill = over(t().input, canvas());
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
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .gap(4.0)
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
                &crate::state::i18n::tr_source(ui.primary_load_label()),
                muted(),
            )
            .on_press(|s: &mut State| s.browser_toggle_load()),
        )
        // The pill sits 8px from the controls (`gap-1` plus `mx-1`): an empty child adds one gap.
        .child(spacer().size(Size::Fixed(0.0), Size::Fixed(1.0)))
        .child(
            row()
                .key("browser.address.pill")
                .size(Size::Grow(1.0), Size::Fixed(32.0))
                .fill(input_fill)
                // `focus-within:border-border`: the outline appears while the field has focus.
                .border(
                    if state.browser_address_focused() {
                        over(t().border, input_fill)
                    } else {
                        Color::TRANSPARENT
                    },
                    1.0,
                )
                .radius(RADIUS_LG)
                .padding(Edges::xy(8.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(El::icon(icons::svg(AppIcon::Globe), ICON_MD, muted()))
                .child(input.size(Size::Grow(1.0), Size::Fixed(28.0))),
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
                        .size(Size::Fixed(16.0), Size::Fixed(24.0))
                        .center()
                        .child(dot(status_color(state))),
                )
            },
        )
}

/// A toolbar button that stays filled while what it controls is on.
fn toolbar_toggle(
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
fn toolbar_button(state: &State, icon: AppIcon, key: &str, label: &str, color: Color) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key, label)
        .frame(row())
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .fill(if hovered {
            fg_u8(ALPHA_HOVER_STRONG)
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
        .radius(RADIUS_MD)
        .center()
        .child(El::icon(
            icons::svg(icon),
            ICON_MD,
            if hovered && color != dim() {
                fg_text()
            } else {
                color
            },
        ))
}

/// One row of the toolbar overflow menu.
fn browser_menu_item(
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
        text_width_px(hint, FS_TINY, false) + 8.0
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
                .size(Size::Fixed(menu_w - 12.0), Size::Fixed(26.0))
                .radius(RADIUS_SM)
                .padding(Edges::xy(8.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(
                    El::text(
                        fit_text(label, FS_SMALL, label_w, false),
                        FS_SMALL,
                        fg_text(),
                    )
                    .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                )
                .then_if(!hint.is_empty(), |row_el| {
                    row_el.child(
                        El::text(hint, FS_TINY, muted())
                            .size(Size::Fixed(hint_w), Size::Fixed(14.0)),
                    )
                }),
            press,
        );
    *menu = std::mem::replace(menu, col()).child(child);
}

/// Toolbar overflow menu anchored under the ellipsis button.
fn browser_menu(state: &State, panel_x: f32, panel_y: f32, panel_w: f32) -> El {
    let ui = state.browser();
    let menu_w = 236.0_f32.min((panel_w - 24.0).max(180.0));
    let row_h = 26.0_f32;
    let mut menu = col()
        .key("browser.menu")
        .role("menu")
        .label(tr("browser.menu.title"))
        .size(Size::Fixed(menu_w), Size::Fixed(431.0))
        .absolute(
            panel_x + (panel_w - menu_w - 10.0).max(8.0),
            panel_y + HEADER_H + ADDRESS_H + 3.0,
        )
        .fill(t().sidebar)
        .border(over(t().border, canvas()), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(6.0, 6.0))
        .gap(2.0)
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
        &super::overlays::shortcut("F"),
        |s| {
            s.browser_close_menu();
            s.browser_find_open();
        },
    );
    // Zoom row: minus, percent, plus, reset.
    let zoom_key = "browser.menu.zoom";
    menu = menu.child(
        row()
            .key("browser.menu.zoomrow")
            .size(Size::Fixed(menu_w - 12.0), Size::Fixed(row_h))
            .padding(Edges::xy(8.0, 0.0))
            .gap(4.0)
            .align(Align::Center)
            .child(El::text(tr("browser.menu.zoom"), FS_SMALL, fg_text()).size(
                Size::Fixed((menu_w - 12.0 - 140.0).max(40.0)),
                Size::Fixed(16.0),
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
                        .size(Size::Fixed(24.0), Size::Fixed(24.0))
                        .radius(RADIUS_SM)
                        .center()
                        .child(El::text("−", FS_SMALL, muted())),
                    |s: &mut State| s.browser_zoom_step(-10),
                ),
            )
            .child(
                El::text(format!("{}%", ui.zoom), FS_SMALL, fg_text())
                    .key("browser.menu.zoom.value")
                    .size(Size::Fixed(44.0), Size::Fixed(16.0)),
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
                        .size(Size::Fixed(24.0), Size::Fixed(24.0))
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
                        .size(Size::Fixed(24.0), Size::Fixed(24.0))
                        .radius(RADIUS_SM)
                        .center()
                        .child(El::text("↺", FS_SMALL, muted())),
                    |s: &mut State| s.browser_zoom_step(0),
                ),
            ),
    );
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
        &super::overlays::shortcut("R"),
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
    browser_menu_item(
        state,
        &mut menu,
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
        &mut menu,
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
        &mut menu,
        menu_w,
        "browser.clear.cache",
        &tr("browser.clear_cache"),
        "",
        |s| {
            s.browser_ask_clear(BrowserClearKind::Cache);
        },
    );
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
    menu
}

/// Star toggle in the address row: saves or removes the current page.
fn browser_bookmark_button(state: &State) -> El {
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
fn browser_lib_button(state: &State, key: &str, glyph: AppIcon, label: &str, active: bool) -> El {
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

/// New Tab page: a centered empty state, or Suggested tiles from bookmarks and recent visits.
fn browser_new_tab_page(state: &State, width: f32, height: f32) -> El {
    let ui = state.browser();
    let bookmarks: Vec<(String, String)> = ui
        .bookmarks
        .iter()
        .map(|b| (b.title.clone(), b.url.clone()))
        .collect();
    let recent: Vec<(String, String)> = ui
        .history
        .iter()
        .filter(|entry| !ui.is_bookmarked(&entry.url))
        .map(|entry| (entry.title.clone(), entry.url.clone()))
        .collect();
    let has_suggested = !bookmarks.is_empty() || !recent.is_empty();
    if !has_suggested {
        let hint = tr("terminal_browser.newtab.empty_hint");
        let hint_w = (width - 80.0).clamp(200.0, 384.0);
        let lines = crate::view::text::wrap_to_width(&hint, 14.0, hint_w, false);
        let hint_h = lines.len().max(1) as f32 * 22.0;
        let mut hint_col = col()
            .size(Size::Fixed(hint_w), Size::Fixed(hint_h))
            .gap(0.0);
        for line in lines {
            hint_col = hint_col
                .child(El::text(line, FS_MD, muted()).size(Size::Fixed(hint_w), Size::Fixed(22.0)));
        }
        return col()
            .key("browser.newtab")
            .size(Size::Grow(1.0), Size::Grow(1.0))
            .fill(canvas())
            .align(Align::Center)
            .padding(Edges::xy(0.0, 64.0))
            .gap(10.0)
            .clip()
            .child(
                row()
                    .size(Size::Fixed(52.0), Size::Fixed(52.0))
                    .radius(RADIUS_PILL)
                    .border(t().border, 1.0)
                    .center()
                    .child(El::icon(icons::svg(AppIcon::Globe), ICON_XL, muted())),
            )
            .child(
                El::text(tr("terminal_browser.newtab.title"), FS_LG, fg_text())
                    .semibold()
                    .fit_content()
                    .height(Size::Fixed(24.0)),
            )
            .child(hint_col);
    }
    // Slightly padded, centered 680px column like the reference scroller.
    let inner_w = (width - 24.0).clamp(120.0, 680.0);
    let mut page = col()
        .key("browser.newtab")
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .fill(canvas())
        .padding(Edges {
            left: ((width - inner_w) / 2.0).max(12.0),
            top: 56.0,
            right: ((width - inner_w) / 2.0).max(12.0),
            bottom: 48.0,
        })
        .gap(32.0)
        .clip();
    if !bookmarks.is_empty() {
        page = page.child(newtab_section(
            state,
            "terminal_browser.newtab.bookmarks",
            &bookmarks,
            inner_w,
            "bookmarks",
        ));
    }
    if !recent.is_empty() {
        page = page.child(newtab_section(
            state,
            "terminal_browser.newtab.suggested",
            &recent,
            inner_w,
            "suggested",
        ));
    }
    let _ = height;
    page
}

/// One New Tab section: an uppercase label over a grid of site tiles.
fn newtab_section(
    state: &State,
    label_key: &str,
    items: &[(String, String)],
    inner_w: f32,
    id: &str,
) -> El {
    let cols = if inner_w >= 480.0 { 4 } else { 2 };
    let gap = 8.0;
    let tile_w = ((inner_w - gap * (cols - 1) as f32) / cols as f32).max(80.0);
    let tile_h = if inner_w >= 480.0 { 112.0 } else { 96.0 };
    let mut grid = col().size(Size::Fixed(inner_w), Size::Fixed(0.0)).gap(gap);
    let mut rows_h = 0.0;
    for (row_index, chunk) in items.chunks(cols).enumerate() {
        let mut tile_row = row()
            .size(Size::Fixed(inner_w), Size::Fixed(tile_h))
            .align(Align::Start)
            .gap(gap);
        for (index, (title, url)) in chunk.iter().enumerate() {
            let key = format!("browser.newtab.tile.{id}.{row_index}.{index}");
            let label_text = if title.trim().is_empty() { url } else { title };
            let shown = fit_text(label_text, 14.0, (tile_w - 14.0).max(24.0), false);
            let url_owned = url.clone();
            let hovered = is_hovered(state, &key);
            let label_w = (tile_w - 12.0).max(24.0);
            tile_row = tile_row.child(
                crate::view::widgets::press::Pressable::new(key, label_text)
                    .frame(
                        col()
                            .size(Size::Fixed(tile_w), Size::Fixed(tile_h))
                            .radius(RADIUS_2XL)
                            .then_if(hovered, |el| el.fill(fg_u8(ALPHA_SOFT)))
                            .align(Align::Center)
                            .justify(Justify::Center)
                            .gap(12.0),
                    )
                    .on_press(move |s: &mut State| s.browser_navigate_to(&url_owned))
                    .child(favicon_tile(
                        &state.browser().favicon_letter_for(title, url),
                        34.0,
                    ))
                    .child(
                        row()
                            .size(Size::Fixed(label_w), Size::Fixed(20.0))
                            .justify(Justify::Center)
                            .child(El::text(shown, FS_MD, fg_text()).fit_content()),
                    ),
            );
        }
        rows_h += tile_h + gap;
        grid = grid.child(tile_row);
    }
    if rows_h > 0.0 {
        rows_h -= gap;
    }
    grid.style.height = Size::Fixed(rows_h);
    col()
        .size(Size::Fixed(inner_w), Size::Fixed(23.0 + rows_h))
        .gap(8.0)
        .child(
            El::text(tr(label_key).to_uppercase(), FS_3XS, muted())
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(15.0)),
        )
        .child(grid)
}

/// Library drawer over the page viewport: history, bookmarks or downloads.
fn browser_library_overlay(state: &State, x: f32, y: f32, w: f32, h: f32) -> Option<El> {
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
fn empty_drawer_row(width: f32, message: &str) -> El {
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

fn browser_find_row(state: &State, panel_w: f32) -> El {
    let ui = state.browser();
    let find_fill = over(t().input, canvas());
    let find = El::text_input("browser.find", ui.find_query.clone(), FS_SMALL, fg_text())
        .placeholder(tr("browser.find_in_page"))
        .fill(find_fill)
        .border(over(t().border, find_fill), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .on_input(|s: &mut State, text: &str| s.browser_find_input(text))
        .on_submit(|s: &mut State, text: &str| s.browser_find_submit(text));
    let show_summary = panel_w >= 420.0;
    let summary = fit_text(
        &ui.find_summary(),
        FS_CAPTION,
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
        .padding(edges(12.0, 0.0, 12.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(field_w), Size::Fixed(26.0))
                .align(Align::Center)
                .child(find),
        );
    if !summary.is_empty() {
        row_el = row_el.child(
            El::text(summary, FS_CAPTION, muted())
                .key("browser.find.summary")
                .size(Size::Fixed(84.0), Size::Fixed(16.0)),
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
                14.0,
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
                14.0,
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
                14.0,
                muted(),
            )
            .on_press(|s: &mut State| s.browser_find_close()),
        )
}

/// A 1px vertical rule separating control groups in the find row.
fn find_divider() -> El {
    row()
        .size(Size::Fixed(1.0), Size::Fixed(16.0))
        .fill(divider())
}

fn browser_main_row(state: &State, width: f32, height: f32, page_label: &str) -> El {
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
        .padding(edges(1.0, 0.0, 0.0, 0.0))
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

fn hairline_vertical(height: f32) -> El {
    col()
        .size(Size::Fixed(1.0), Size::Fixed(height))
        .fill(divider())
}

fn browser_tabs(state: &State, body_h: f32) -> El {
    let ui = state.browser();
    let mut tabs = col()
        .key("browser.tabs")
        .role("group")
        .label(tr("browser.open_pages"))
        .size(Size::Fixed(TABS_W), Size::Fixed(body_h))
        .fill(t().sidebar)
        .clip()
        .gap(0.0);
    let header = row()
        .key("browser.tabs.header")
        .size(Size::Fixed(TABS_W), Size::Fixed(32.0))
        .padding(edges(12.0, 0.0, 8.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(
            El::text(
                tr_args("browser.pages_count", &[("n", Arg::Usize(ui.tabs.len()))]),
                FS_CAPTION,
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
        return tabs.child(
            row()
                .size(Size::Fixed(TABS_W), Size::Fixed(40.0))
                .padding(edges(12.0, 0.0, 12.0, 0.0))
                .align(Align::Center)
                .child(
                    El::text(tr("browser.no_open_pages"), FS_SMALL, dim())
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                ),
        );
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
        let url = fit_middle(&target.url, FS_TINY, TABS_W - 24.0);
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
                    .padding(edges(12.0, 2.0, 12.0, 2.0))
                    .gap(1.0)
                    .child(
                        row()
                            .size(Size::Grow(1.0), Size::Fixed(24.0))
                            .gap(5.0)
                            .align(Align::Center)
                            .child(favicon_tile(&letter, 14.0))
                            .child(
                                El::text(
                                    title,
                                    FS_SMALL,
                                    if active { fg_text() } else { fg_body() },
                                )
                                .medium()
                                .size(Size::Grow(1.0), Size::Fixed(16.0)),
                            )
                            .child(crate::view::widgets::controls::icon_button(
                                state,
                                IconButtonSpec::new(
                                    &close_key,
                                    &tr("terminal_browser.tab.close"),
                                    icons::svg(AppIcon::Close),
                                )
                                .icon_size(ICON_XS)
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
                        El::text(url, FS_TINY, muted()).size(Size::Grow(1.0), Size::Fixed(16.0)),
                    ),
                move |s: &mut State| s.browser_select_tab(&id),
            ),
        );
    }
    tabs
}

fn browser_viewport(state: &State, width: f32, height: f32, page_label: &str) -> El {
    let ui = state.browser();
    if ui.overlay != BrowserOverlay::None || ui.menu_open {
        // The drawer and overflow menu sit over the page; keep the page surface painted
        // underneath and clip it so its text cannot show through the overlay.
        return col()
            .key("browser.viewport")
            .size(Size::Fixed(width), Size::Fixed(height))
            .fill(canvas())
            .clip();
    }
    let image = decoded_live_frame(ui)
        .or_else(|| ui.screenshot_png.as_deref().and_then(decoded_screenshot));
    let failed = !ui.page.loading && !ui.status.is_connected() && !ui.page.url.trim().is_empty();
    let content = if ui.prompt.is_some() && image.is_none() {
        // Placeholder text would paint through the prompt card.
        col()
            .key("browser.parked")
            .size(Size::Grow(1.0), Size::Grow(1.0))
    } else if ui.new_tab {
        browser_new_tab_page(state, width, height)
    } else if let Some(failure) = &ui.load_failure {
        browser_load_failure(state, failure, width)
    } else if failed {
        let reason = fit_text(
            &crate::state::browser_status_text(&ui.status),
            FS_CAPTION,
            (width - 48.0).max(80.0),
            false,
        );
        col()
            .key("browser.error")
            .size(Size::Grow(1.0), Size::Grow(1.0))
            .center()
            .gap(8.0)
            .padding(edges(20.0, 0.0, 20.0, 0.0))
            .child(
                row()
                    .size(Size::Fixed(40.0), Size::Fixed(40.0))
                    .fill(over(wash(red(), 30), canvas()))
                    .border(over(wash(red(), 130), canvas()), 1.0)
                    .radius(RADIUS_MD)
                    .center()
                    .child(El::icon(icons::svg(AppIcon::Globe), ICON_LG_PLUS, red())),
            )
            .child(
                El::text(tr("browser.page_unavailable"), FS_LABEL, fg_text())
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(18.0)),
            )
            .child(
                El::text(
                    fit_text(page_label, FS_CAPTION, (width - 48.0).max(80.0), false),
                    FS_CAPTION,
                    muted(),
                )
                .fit_content()
                .height(Size::Fixed(16.0)),
            )
            .child(
                El::text(reason, FS_CAPTION, muted())
                    .fit_content()
                    .height(Size::Fixed(16.0)),
            )
            .child(
                small_button(
                    state,
                    &tr("browser.refresh"),
                    "browser.error.retry",
                    (text_width_px(&tr("browser.refresh"), FS_SMALL, true) + 24.0).max(84.0),
                )
                .border(over(divider(), canvas()), 1.0)
                .fill(fg_u8(ALPHA_SOFT))
                .on_press(|s: &mut State| s.browser_refresh()),
            )
    } else if let Some(image) = image {
        row()
            .size(Size::Grow(1.0), Size::Grow(1.0))
            .clip()
            .align(Align::Center)
            .justify(Justify::Center)
            .child(
                El::image(image)
                    .size(Size::Fixed(width), Size::Fixed(height))
                    .clip(),
            )
    } else {
        let hint = if ui.page.loading {
            let percent = ui.load_percent();
            if percent > 0 {
                tr_args(
                    "browser.loading_pct",
                    &[("percent", Arg::Usize(percent as usize))],
                )
            } else {
                tr("browser.loading")
            }
        } else {
            tr("browser.load_hint")
        };
        let letter = ui.favicon_letter();
        col()
            .key(if ui.page.loading {
                "browser.loading"
            } else {
                "browser.empty"
            })
            .size(Size::Grow(1.0), Size::Grow(1.0))
            .center()
            .gap(8.0)
            .padding(edges(20.0, 0.0, 20.0, 0.0))
            .child(favicon_tile(&letter, 34.0))
            .child(
                El::text(
                    fit_text(page_label, FS_LABEL, (width - 48.0).max(80.0), true),
                    FS_LABEL,
                    fg_body(),
                )
                .fit_content()
                .height(Size::Fixed(18.0)),
            )
            .child(
                El::text(
                    fit_text(&hint, FS_CAPTION, (width - 48.0).max(80.0), false),
                    FS_CAPTION,
                    muted(),
                )
                .fit_content()
                .height(Size::Fixed(16.0)),
            )
    };
    let cursor_role = ui.cursor.role();
    let mut view = col()
        .key("browser.viewport")
        .role(cursor_role)
        .label(tr("browser.browser_page"))
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(canvas())
        .clip();
    // The download banner floats over the bottom edge: page text must end above it, since
    // text of one layer paints over every fill of that layer.
    view = if ui.download_notice().is_some() {
        let notice = ui.notice.as_deref().is_some_and(|n| !n.trim().is_empty());
        let reserve = if notice { 64.0 } else { 36.0 };
        view.child(
            col()
                .size(
                    Size::Fixed(width),
                    Size::Fixed((height - reserve).max(10.0)),
                )
                .clip()
                .child(content),
        )
    } else {
        view.child(content)
    };
    if ui.page.loading {
        let progress = ui.load_progress.clamp(0.0, 1.0);
        let filled = (width * progress).max(2.0).min(width);
        view = view.child(
            row()
                .key("browser.progress")
                .size(Size::Fixed(width), Size::Fixed(2.0))
                .absolute(0.0, 0.0)
                .fill(divider())
                .child(
                    row()
                        .size(Size::Fixed(filled), Size::Fixed(2.0))
                        .fill(accent()),
                ),
        );
    }
    // One width and one quiet outline for the notes that stack at the page's foot.
    let banner_w = (width - 20.0).clamp(80.0, 440.0);
    if !ui.preedit.is_empty() {
        let shown = fit_text(
            &tr_args("browser.composition", &[("text", Arg::Str(&ui.preedit))]),
            FS_CAPTION,
            (width - 40.0).max(80.0),
            false,
        );
        view = view.child(
            row()
                .key("browser.preedit")
                .size(Size::Fixed(banner_w), Size::Fixed(24.0))
                .absolute(
                    10.0,
                    (height
                        - if ui.download_notice().is_some()
                            || ui
                                .notice
                                .as_deref()
                                .is_some_and(|notice| !notice.trim().is_empty())
                        {
                            88.0
                        } else {
                            32.0
                        })
                    .max(10.0),
                )
                .fill(t().sidebar)
                .border(over(divider(), canvas()), 1.0)
                .radius(RADIUS_SM)
                .padding(edges(8.0, 0.0, 8.0, 0.0))
                .align(Align::Center)
                .child(El::text(shown, FS_CAPTION, fg_body())),
        );
    }
    let notice_present = ui
        .notice
        .as_deref()
        .is_some_and(|notice| !notice.trim().is_empty());
    if let Some(download) = ui.download_notice() {
        let label = crate::state::browser_download_text(download);
        let shown = fit_text(&label, FS_TINY, (banner_w - 72.0).max(80.0), false);
        let banner_y = (height - if notice_present { 60.0 } else { 32.0 }).max(10.0);
        view = view.child(
            row()
                .key("browser.download")
                .size(Size::Fixed(banner_w), Size::Fixed(24.0))
                .absolute(10.0, banner_y)
                .fill(t().sidebar)
                .border(over(divider(), canvas()), 1.0)
                .radius(RADIUS_SM)
                .padding(edges(8.0, 0.0, 4.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(El::text(shown, FS_TINY, fg_body()).size(Size::Grow(1.0), Size::Fixed(16.0)))
                .child(
                    small_button(
                        state,
                        &tr("browser.dismiss"),
                        "browser.download.dismiss",
                        60.0,
                    )
                    .on_press(|s: &mut State| s.browser_dismiss_downloads()),
                ),
        );
    }
    if let Some(notice) = ui
        .notice
        .as_deref()
        .filter(|notice| !notice.trim().is_empty())
    {
        let shown = fit_text(notice, FS_TINY, (width - 30.0).max(80.0), false);
        view = view.child(
            row()
                .key("browser.notice")
                .size(Size::Fixed(banner_w), Size::Fixed(22.0))
                .absolute(10.0, (height - 32.0).max(10.0))
                .fill(t().sidebar)
                .border(divider(), 1.0)
                .radius(RADIUS_SM)
                .padding(edges(8.0, 0.0, 8.0, 0.0))
                .align(Align::Center)
                .child(El::text(shown, FS_TINY, muted())),
        );
    }
    if let Some(cursor) = &ui.agent_cursor {
        let cx = cursor.x.clamp(0.0, (width - 16.0).max(0.0));
        let cy = cursor.y.clamp(0.0, (height - 20.0).max(0.0));
        view = view.child(
            row()
                .key("browser.agent_cursor_glow")
                .size(Size::Fixed(22.0), Size::Fixed(28.0))
                .absolute((cx - 4.0).max(0.0), (cy - 4.0).max(0.0))
                .border(accent(), 1.0)
                .radius(RADIUS_SM)
                .flash(crate::view::widgets::enter::browser_agent_glow()),
        );
        view = view.child(
            row()
                .key("browser.agent_cursor")
                .size(Size::Fixed(14.0), Size::Fixed(20.0))
                .absolute(cx, cy)
                .fill(accent())
                .border(over(crate::view::brand::white(235), accent()), 2.0)
                .radius(RADIUS_CHIP),
        );
        let label_w = (text_width_px(&cursor.label, FS_TINY, false) + 12.0).clamp(36.0, 140.0);
        let lx = (cx + 16.0).min((width - label_w).max(0.0));
        let ly = (cy + 14.0).min((height - 20.0).max(0.0));
        view = view.child(
            row()
                .key("browser.agent_cursor_label")
                .size(Size::Fixed(label_w), Size::Fixed(18.0))
                .absolute(lx, ly)
                .fill(t().sidebar)
                .border(accent(), 1.0)
                .radius(RADIUS_SM)
                .align(Align::Center)
                .justify(Justify::Center)
                .child(El::text(
                    fit_text(&cursor.label, FS_TINY, label_w - 8.0, false),
                    FS_TINY,
                    fg_text(),
                )),
        );
        if cursor.pulse > 0 {
            let ring = 22.0;
            let rx = (cx - ring / 2.0 + 6.0).max(0.0);
            let ry = (cy - ring / 2.0 + 8.0).max(0.0);
            view = view.child(
                row()
                    .key("browser.agent_cursor_ripple")
                    .size(Size::Fixed(ring), Size::Fixed(ring))
                    .absolute(rx, ry)
                    .border(accent(), 2.0)
                    .radius(ring / 2.0),
            );
        }
    }
    if let Some(prompt) = &ui.prompt {
        view = view.child(browser_prompt_layer(state, prompt, width, height));
    }
    view
}

/// Host part of `url` for messages (no scheme, credentials, port or path).
fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if authority.starts_with('[') {
        return authority
            .split_once(']')
            .map_or_else(|| authority.to_owned(), |(host, _)| format!("{host}]")); // i18n-ignore
    }
    authority.split(':').next().unwrap_or(authority).to_owned()
}

fn is_local_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "0.0.0.0") || host.ends_with(".localhost")
}

/// Title and description for a failed load.
fn load_failure_copy(failure: &LoadFailure) -> (String, String) {
    let host = url_host(&failure.url);
    match failure.kind {
        LoadFailureKind::NotFound => (
            tr_args(
                "terminal_browser.load.dns_title",
                &[("host", Arg::Str(&host))],
            ),
            tr("terminal_browser.load.dns_desc"),
        ),
        LoadFailureKind::Refused if is_local_host(&host) => (
            tr_args(
                "terminal_browser.load.not_running_title",
                &[("host", Arg::Str(&host))],
            ),
            tr("terminal_browser.load.not_running_desc"),
        ),
        LoadFailureKind::Refused => (
            tr_args(
                "terminal_browser.load.refused_title",
                &[("host", Arg::Str(&host))],
            ),
            tr("terminal_browser.load.refused_desc"),
        ),
        LoadFailureKind::Timeout => (
            tr_args(
                "terminal_browser.load.timeout_title",
                &[("host", Arg::Str(&host))],
            ),
            tr("terminal_browser.load.refused_desc"),
        ),
        LoadFailureKind::Offline => (
            tr("terminal_browser.load.offline_title"),
            tr("terminal_browser.load.offline_desc"),
        ),
        LoadFailureKind::Reset => (
            tr_args(
                "terminal_browser.load.reset_title",
                &[("host", Arg::Str(&host))],
            ),
            tr("terminal_browser.load.refused_desc"),
        ),
        LoadFailureKind::Certificate => (
            tr("terminal_browser.load.insecure_title"),
            tr_args(
                "terminal_browser.load.cert_desc",
                &[("host", Arg::Str(&host))],
            ),
        ),
        LoadFailureKind::Other => (
            tr("terminal_browser.load.other_title"),
            failure.error.trim_start_matches("net::").to_owned(),
        ),
    }
}

/// Page shown in place of a main frame that failed to load.
fn browser_load_failure(state: &State, failure: &LoadFailure, width: f32) -> El {
    let (title, description) = load_failure_copy(failure);
    let text_w = (width - 48.0).clamp(80.0, 560.0);
    let retry = tr("terminal_browser.load.retry");
    let external = tr("terminal_browser.load.open_external");
    let buttons_w = action_button_width(&retry) + action_button_width(&external) + 8.0;
    col()
        .key("browser.error")
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .center()
        .gap(8.0)
        .padding(edges(24.0, 0.0, 24.0, 0.0))
        .child(
            row()
                .size(Size::Fixed(40.0), Size::Fixed(40.0))
                .fill(over(wash(red(), 30), canvas()))
                .border(over(wash(red(), 130), canvas()), 1.0)
                .radius(RADIUS_MD)
                .center()
                .child(El::icon(icons::svg(AppIcon::Globe), ICON_LG_PLUS, red())),
        )
        .child(centered_line(&title, 20.0, text_w, true, fg_text(), 26.0))
        .child(centered_line(
            &description,
            FS_SMALL,
            text_w,
            false,
            muted(),
            18.0,
        ))
        .child(centered_line(
            &failure.url,
            FS_CAPTION,
            text_w,
            false,
            dim(),
            16.0,
        ))
        .child(
            row()
                .gap(8.0)
                .size(Size::Fixed(buttons_w), Size::Fixed(28.0))
                .child(action_button(
                    state,
                    "browser.error.retry",
                    &retry,
                    true,
                    |s: &mut State| {
                        s.browser_load_retry();
                    },
                ))
                .child(action_button(
                    state,
                    "browser.error.external",
                    &external,
                    false,
                    |s: &mut State| s.browser_load_open_external(),
                )),
        )
}

/// One text line sized to its measured width so a centring column places it exactly.
fn centered_line(text: &str, size: f32, max_w: f32, medium: bool, color: Color, height: f32) -> El {
    let shown = fit_text(text, size, max_w, medium);
    let width = (text_width_px(&shown, size, medium) + 2.0).min(max_w);
    let line = El::text(shown, size, color).size(Size::Fixed(width), Size::Fixed(height));
    if medium { line.medium() } else { line }
}

fn action_button_width(label: &str) -> f32 {
    (text_width_px(label, FS_SMALL, true) + 28.0).max(72.0)
}

fn action_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let width = action_button_width(label);
    let (fill, text) = if primary {
        (
            if hovered {
                over(crate::view::brand::white(25), t().primary)
            } else {
                t().primary
            },
            t().primary_foreground,
        )
    } else {
        (
            if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            },
            fg_text(),
        )
    };
    let mut button = crate::view::widgets::press::Pressable::new(key, label)
        .rest(fill)
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(28.0))
                .radius(RADIUS_SM)
                .center()
                .child(El::text(label, FS_SMALL, text).medium().size(
                    Size::Fixed((text_width_px(label, FS_SMALL, true) + 2.0).min(width - 8.0)),
                    Size::Fixed(16.0),
                )),
            on_press,
        );
    if !primary {
        button = button.border(over(t().border, canvas()), 1.0);
    }
    button
}

/// Scrim plus a card for the prompt the page is parked on.
fn browser_prompt_layer(state: &State, prompt: &PagePrompt, width: f32, height: f32) -> El {
    let ui = state.browser();
    let card_w = (width - 24.0).clamp(120.0, 380.0).floor();
    let inner_w = card_w - 28.0;
    let card_fill = t().sidebar;
    let field_fill = over(t().input, card_fill);
    let field = |key: &'static str, value: String, placeholder: String| {
        El::text_input(key, value, FS_SMALL, fg_text())
            .placeholder(placeholder)
            .fill(field_fill)
            .border(over(t().border, field_fill), 1.0)
            .radius(RADIUS_SM)
            .padding(edges(8.0, 0.0, 8.0, 0.0))
            .size(Size::Fixed(inner_w), Size::Fixed(28.0))
    };
    let (title, body) = match prompt.kind {
        PagePromptKind::Alert | PagePromptKind::Confirm | PagePromptKind::Prompt => (
            if prompt.origin.is_empty() {
                tr("terminal_browser.prompt.says_anonymous")
            } else {
                tr_args(
                    "terminal_browser.prompt.says",
                    &[("origin", Arg::Str(&prompt.origin))],
                )
            },
            prompt.message.clone(),
        ),
        PagePromptKind::BeforeUnload => (
            tr("terminal_browser.prompt.leave_title"),
            tr("terminal_browser.prompt.leave_body"),
        ),
        PagePromptKind::HttpAuth { .. } => (
            tr("terminal_browser.prompt.auth_sign_in"),
            tr_args(
                "terminal_browser.prompt.auth_description",
                &[("origin", Arg::Str(&prompt.origin))],
            ),
        ),
        PagePromptKind::FileChooser { multiple } => (
            tr(if multiple {
                "terminal_browser.prompt.file_title_many"
            } else {
                "terminal_browser.prompt.file_title_one"
            }),
            tr(match (ui.file_chooser, multiple) {
                (true, true) => "upload.hint_many",
                (true, false) => "upload.hint_one",
                (false, true) => "terminal_browser.prompt.file_hint_many",
                (false, false) => "terminal_browser.prompt.file_hint_one",
            }),
        ),
    };
    // Absolute cards do not size to their content: add the child heights up front. When the page
    // area is short (small window, logs open) the card tightens so its buttons stay visible.
    let title_lines = crate::view::text::wrap_to_width(&title, FS_BODY, inner_w, false)
        .len()
        .clamp(1, 2);
    let body_lines = crate::view::text::wrap_to_width(&body, FS_SMALL, inner_w, false)
        .len()
        .max(1);
    let measure = |gap: f32, pad: f32, body_max: usize, realm: bool| {
        let mut heights = vec![
            18.0 * title_lines as f32,
            17.0 * body_lines.min(body_max).max(1) as f32,
            28.0, // buttons
        ];
        match prompt.kind {
            PagePromptKind::HttpAuth { retry } => {
                heights.extend([28.0, 28.0]);
                if retry {
                    heights.push(17.0);
                }
                if realm && !prompt.message.is_empty() {
                    heights.push(17.0);
                }
            }
            PagePromptKind::Prompt => heights.push(28.0),
            PagePromptKind::FileChooser { .. } if !ui.file_chooser => heights.push(28.0),
            _ => {}
        }
        2.0 * pad + heights.iter().sum::<f32>() + gap * (heights.len() as f32 - 1.0)
    };
    let avail = (height - 16.0).max(0.0);
    let tight = measure(8.0, 12.0, 8, true) > avail;
    let (gap, pad_y, body_max, show_realm) = if tight {
        (4.0, 8.0, 3, false)
    } else {
        (8.0, 12.0, 8, true)
    };
    let card_h = measure(gap, pad_y, body_max, show_realm);
    let card_top = if tight {
        8.0
    } else {
        (height * 0.14).max(12.0).round()
    };
    let mut card = col()
        .key("browser.prompt.card")
        .role("dialog")
        .label(title.clone())
        .size(Size::Fixed(card_w), Size::Fixed(card_h))
        .absolute(((width - card_w) / 2.0).round(), card_top)
        .fill(card_fill)
        .border(over(t().border, card_fill), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(14.0, pad_y, 14.0, pad_y))
        .gap(gap)
        .child(
            El::text(title, FS_BODY, fg_text())
                .medium()
                .wrap()
                .max_lines(2)
                .size(Size::Fixed(inner_w), Size::Fixed(18.0 * title_lines as f32)),
        )
        .child(
            El::text(body, FS_SMALL, fg_body())
                .wrap()
                .max_lines(body_max as u16)
                .size(
                    Size::Fixed(inner_w),
                    Size::Fixed(17.0 * body_lines.min(body_max).max(1) as f32),
                ),
        );
    if let PagePromptKind::HttpAuth { retry: true } = prompt.kind {
        card = card.child(
            El::text(tr("terminal_browser.prompt.auth_retry"), FS_SMALL, red())
                .wrap()
                .size(Size::Fixed(inner_w), Size::Auto),
        );
    }
    if show_realm
        && matches!(prompt.kind, PagePromptKind::HttpAuth { .. })
        && !prompt.message.is_empty()
    {
        card = card.child(
            El::text(prompt.message.clone(), FS_CAPTION, muted())
                .wrap()
                .max_lines(2)
                .size(Size::Fixed(inner_w), Size::Auto),
        );
    }
    match prompt.kind {
        PagePromptKind::Prompt => {
            card = card.child(
                field(
                    "browser.prompt.text",
                    ui.prompt_input.clone(),
                    String::new(),
                )
                .on_input(|s: &mut State, text: &str| s.browser_prompt_set_text(text))
                .on_submit(|s: &mut State, _: &str| s.browser_prompt_reply(true)),
            );
        }
        PagePromptKind::FileChooser { .. } if !ui.file_chooser => {
            card = card.child(
                field(
                    "browser.prompt.text",
                    ui.prompt_input.clone(),
                    tr("terminal_browser.prompt.file_placeholder"),
                )
                .on_input(|s: &mut State, text: &str| s.browser_prompt_set_text(text))
                .on_submit(|s: &mut State, _: &str| s.browser_prompt_reply(true)),
            );
        }
        PagePromptKind::HttpAuth { .. } => {
            card = card
                .child(
                    field(
                        "browser.prompt.user",
                        ui.prompt_user.clone(),
                        tr("terminal_browser.prompt.auth_username"),
                    )
                    .on_input(|s: &mut State, text: &str| s.browser_prompt_set_user(text)),
                )
                .child(
                    field(
                        "browser.prompt.pass",
                        ui.prompt_pass_shown(),
                        tr("terminal_browser.prompt.auth_password"),
                    )
                    .on_input(|s: &mut State, text: &str| s.browser_prompt_set_pass(text))
                    .on_submit(|s: &mut State, _: &str| s.browser_prompt_reply(true)),
                );
        }
        _ => {}
    }
    let (cancel, confirm) = match prompt.kind {
        PagePromptKind::Alert => (None, tr("terminal_browser.prompt.ok")),
        PagePromptKind::Confirm | PagePromptKind::Prompt => (
            Some(tr("terminal_browser.prompt.cancel")),
            tr("terminal_browser.prompt.ok"),
        ),
        PagePromptKind::BeforeUnload => (
            Some(tr("terminal_browser.prompt.stay")),
            tr("terminal_browser.prompt.leave"),
        ),
        PagePromptKind::HttpAuth { .. } => (
            Some(tr("terminal_browser.prompt.cancel")),
            tr("terminal_browser.prompt.auth_sign_in"),
        ),
        PagePromptKind::FileChooser { multiple } => (
            Some(tr("terminal_browser.prompt.cancel")),
            tr(match (ui.file_chooser, multiple) {
                (true, true) => "upload.choose_many",
                (true, false) => "upload.choose_one",
                (false, _) => "terminal_browser.prompt.file_attach",
            }),
        ),
    };
    let choose = ui.file_chooser && matches!(prompt.kind, PagePromptKind::FileChooser { .. });
    let mut buttons = row()
        .gap(8.0)
        .justify(Justify::End)
        .size(Size::Fixed(inner_w), Size::Fixed(28.0));
    if let Some(cancel) = cancel {
        buttons = buttons.child(action_button(
            state,
            "browser.prompt.cancel",
            &cancel,
            false,
            |s: &mut State| s.browser_prompt_reply(false),
        ));
    }
    buttons = buttons.child(action_button(
        state,
        "browser.prompt.confirm",
        &confirm,
        true,
        move |s: &mut State| {
            if choose {
                s.browser_prompt_choose_files();
            } else {
                s.browser_prompt_reply(true);
            }
        },
    ));
    card = card.child(buttons);
    // The scrim and the card are siblings so both paint above the page content.
    col()
        .key("browser.prompt")
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(4)
        .child(
            row()
                .key("browser.prompt.scrim")
                .size(Size::Fixed(width), Size::Fixed(height))
                .absolute(0.0, 0.0)
                .fill(over(crate::view::brand::black(110), canvas())),
        )
        .child(card)
}

fn browser_logs(state: &State, width: f32, height: f32) -> El {
    let ui = state.browser();
    let console_active = ui.log_tab == BrowserLogTab::Console;
    let tab_w = ((width - 18.0 - 48.0 - 24.0 - 4.0 * 4.0 - 4.0) / 2.0).clamp(56.0, 150.0);
    let header = row()
        .key("browser.logs.header")
        .size(Size::Fixed(width), Size::Fixed(30.0))
        .fill(t().sidebar)
        .padding(edges(12.0, 0.0, 8.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .child(
            log_tab_button(
                state,
                "browser.logs.console",
                &tr_args(
                    "browser.console_count",
                    &[("n", Arg::Usize(ui.console.len()))],
                ),
                console_active,
                tab_w,
            )
            .on_press(|s: &mut State| s.browser_show_logs(BrowserLogTab::Console)),
        )
        .child(
            log_tab_button(
                state,
                "browser.logs.network",
                &tr_args(
                    "browser.network_count",
                    &[("n", Arg::Usize(ui.network.len()))],
                ),
                !console_active,
                tab_w,
            )
            .on_press(|s: &mut State| s.browser_show_logs(BrowserLogTab::Network)),
        )
        .child(spacer())
        .child(
            small_button(state, &tr("browser.clear"), "browser.logs.clear", 48.0)
                .on_press(|s: &mut State| s.browser_clear_logs()),
        )
        .child(
            icon_button(
                state,
                AppIcon::Refresh,
                "browser.logs.refresh",
                &tr("browser.refresh_logs"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| {
                let tab = s.browser().log_tab;
                s.browser_show_logs(tab);
            }),
        );
    let body = if console_active {
        console_lines(state, width, (height - 30.0).max(0.0))
    } else {
        network_lines(state, width, (height - 30.0).max(0.0))
    };
    col()
        .key("browser.logs")
        .role("group")
        .label(tr("browser.logs_aria"))
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(canvas())
        .clip()
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(body)
}

fn log_tab_button(state: &State, key: &str, label: &str, active: bool, width: f32) -> El {
    let hovered = is_hovered(state, key);
    let shown = fit_text(label, FS_CAPTION, (width - 16.0).max(24.0), active);
    crate::view::widgets::press::Pressable::new(key, label)
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .fill(if active {
            fg_u8(ALPHA_HOVER)
        } else if hovered {
            fg_u8(ALPHA_ROW_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM)
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .align(Align::Center)
        .child(El::text(shown, FS_CAPTION, if active { fg_text() } else { muted() }).medium())
}

/// How many log rows fit in a log panel `height` tall.
fn log_max_rows(height: f32) -> usize {
    (((height - 8.0) / LOG_ROW_H).floor() as usize).max(1)
}

fn log_body(lines: Vec<(String, Color)>, width: f32, height: f32, empty: &str) -> El {
    if lines.is_empty() {
        return row()
            .size(Size::Fixed(width), Size::Fixed(height))
            .padding(edges(12.0, 8.0, 12.0, 0.0))
            .child(El::text(empty, FS_CAPTION, dim()));
    }
    let mut body = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(10.0, 5.0, 10.0, 0.0))
        .gap(0.0)
        .clip();
    for (line, color) in &lines {
        body = body.child(
            El::mono(
                crate::view::text::fit_mono_text(line, FS_TINY, (width - 32.0).max(24.0)),
                FS_TINY,
                *color,
            )
            .size(Size::Grow(1.0), Size::Fixed(LOG_ROW_H)),
        );
    }
    body
}

fn console_lines(state: &State, width: f32, height: f32) -> El {
    let console = &state.browser().console;
    let start = console.len().saturating_sub(log_max_rows(height));
    let lines: Vec<(String, Color)> = console
        .iter()
        .skip(start)
        .map(|entry| {
            let level_color = match entry.level.as_str() {
                "error" | "assert" => red(),
                "warning" | "warn" => yellow(),
                _ => fg_body(),
            };
            let mut line = format!("[{}] {}", entry.level, entry.text.replace('\n', " "));
            if !entry.url.is_empty() {
                let _ = write!(line, " · {}", entry.url);
                if let Some(number) = entry.line {
                    let _ = write!(line, ":{number}");
                }
            }
            (line, level_color)
        })
        .collect();
    log_body(lines, width, height, &tr("browser.no_console"))
}

fn network_lines(state: &State, width: f32, height: f32) -> El {
    let network = &state.browser().network;
    let start = network.len().saturating_sub(log_max_rows(height));
    let lines: Vec<(String, Color)> = network
        .iter()
        .skip(start)
        .map(|entry| {
            let status = entry
                .status
                .map(|status| status.to_string())
                .unwrap_or_else(|| {
                    if entry.failed.is_some() {
                        tr("browser.err")
                    } else {
                        "…".to_owned()
                    }
                });
            let color = match entry.status {
                Some(status) if status >= 400 => red(),
                Some(_) => fg_body(),
                None if entry.failed.is_some() => red(),
                None => muted(),
            };
            let mut line = format!("{} {} {}", entry.method, status, entry.url);
            if let Some(failure) = &entry.failed {
                let _ = write!(line, " · {failure}");
            } else if !entry.mime.is_empty() {
                let _ = write!(line, " · {}", entry.mime);
            }
            (line, color)
        })
        .collect();
    log_body(lines, width, height, &tr("browser.no_network"))
}

fn browser_footer(state: &State, panel_w: f32) -> El {
    let ui = state.browser();
    let mut presets = row()
        .key("browser.devices")
        .size(Size::Grow(1.0), Size::Fixed(28.0))
        .gap(4.0)
        .align(Align::Center);
    let desktop = tr("browser.desktop");
    let presets_iter = std::iter::once(("off", desktop.as_str())).chain(
        lumen_integrations::browser::DEVICE_PRESETS
            .iter()
            .map(|preset| (preset.id, preset.name)),
    );
    let entries: Vec<(&str, String, f32, bool)> = presets_iter
        .map(|(id, name)| {
            let label = crate::state::i18n::tr_source(name);
            let width = (text_width_px(&label, FS_CAPTION, false) + 20.0)
                .clamp(56.0, 160.0)
                .ceil();
            let active = if id == "off" {
                ui.device.is_none()
            } else {
                ui.device == Some(id)
            };
            (id, label, width, active)
        })
        .collect();
    let inner_footer_w = (panel_w - 24.0).max(80.0);
    let total_presets: f32 = entries.iter().map(|(_, _, w, _)| *w + 4.0).sum();
    let budget = if total_presets <= inner_footer_w {
        f32::INFINITY
    } else {
        inner_footer_w
    };
    let mut used = 0.0_f32;
    for (id, label, width, active) in entries {
        if budget.is_finite() && used + width + 4.0 > budget && !active && used > 0.0 {
            continue;
        }
        used += width + 4.0;
        let key = format!("browser.device.{id}");
        let hovered = is_hovered(state, &key);
        let preset_id = id.to_owned();
        presets = presets.child(
            crate::view::widgets::press::Pressable::new(
                key,
                tr_args("browser.emulate", &[("label", Arg::Str(&label))]),
            )
            .rest(if active {
                fg_u8(ALPHA_HOVER)
            } else if hovered {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(width), Size::Fixed(24.0))
                    .border(if active { accent() } else { Color::TRANSPARENT }, 1.0)
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text(label, FS_CAPTION, if active { fg_text() } else { muted() })
                            .fit_content(),
                    ),
                move |s: &mut State| {
                    if preset_id == "off" {
                        s.browser_emulate(None);
                    } else {
                        s.browser_emulate(Some(&preset_id));
                    }
                },
            ),
        );
    }
    col()
        .key("browser.footer")
        .size(Size::Grow(1.0), Size::Fixed(36.0))
        .fill(canvas())
        .padding(edges(12.0, 4.0, 12.0, 4.0))
        .gap(4.0)
        .child(presets)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_state(label: &str) -> (State, lumen_core::testutil::TestDir) {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-browser-view", label);
        (State::new_with_data_dir(dir.join("data")), dir)
    }

    #[test]
    fn screenshot_cache_tracks_buffer_contents_not_only_address() {
        let (_state, dir) = temp_state("shot-cache");
        let first_path = dir.join("first.png");
        let second_path = dir.join("second.png");
        let shot = |pixel: u8| lumen_framework::render::Snapshot {
            width: 1,
            height: 1,
            pixels: vec![pixel, 0, 0, 255],
        };
        lumen_framework::render::write_png(&first_path, &shot(10)).expect("writes first PNG");
        lumen_framework::render::write_png(&second_path, &shot(240)).expect("writes second PNG");
        let first_png = std::fs::read(&first_path).expect("reads first PNG");
        let second_png = std::fs::read(&second_path).expect("reads second PNG");
        assert_eq!(first_png.len(), second_png.len());
        let mut buffer = first_png;
        let first = decoded_screenshot(&buffer).expect("decodes first PNG");
        let cached = decoded_screenshot(&buffer).expect("reuses cached image");
        assert!(Arc::ptr_eq(&first, &cached), "same bytes reuse the decode");
        // Rewrite the buffer in place: same pointer and length, new pixels.
        buffer.copy_from_slice(&second_png);
        let changed = decoded_screenshot(&buffer).expect("decodes second PNG");
        assert_ne!(
            *first, *changed,
            "a same-size rewrite must not serve the old image"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
