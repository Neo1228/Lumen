//! Embedded browser panel: address bar with back/forward/reload-or-stop,
//! per-page tab list, find in page, console/network logs, device presets,
//! clearing data and screenshots. The page itself is a live screenshot of the
//! workspace Chrome attached over CDP.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::sync::Arc;

use lumen_framework::Image;

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{BrowserClearKind, BrowserLogTab};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_ROW_HOVER, ALPHA_SOFT, FS_3XS, FS_BODY, FS_CAPTION, FS_LABEL, FS_SMALL,
    FS_TINY, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XS, SHEET_SCRIM_ALPHA, accent, canvas, dim,
    divider, edges, fg_body, fg_text, green, muted, over, red, yellow,
};
use crate::view::widgets::{
    ElExt, dot, hairline, icon_button, is_hovered, overlay_root, scrim, small_button, spacer,
};

const HEADER_H: f32 = 44.0;
const ADDRESS_H: f32 = 44.0;
const FIND_H: f32 = 38.0;
const FOOTER_H: f32 = 68.0;
const TABS_W: f32 = 216.0;
const LOGS_H: f32 = 178.0;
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
    if !ui.open {
        return None;
    }
    let (x, y, panel_w, panel_h) = state.browser_panel_rect(width, height);
    let fill = over(t().border, canvas());
    let page_label = ui.page_label();
    let panel = col()
        .key("browser.panel")
        .role("dialog")
        .label(tr_args(
            "browser.panel_title",
            &[("page", Arg::Str(&page_label))],
        ))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(x, y)
        .fill(canvas())
        .border(fill, 1.0)
        .radius(RADIUS_LG)
        .clip_rounded()
        .gap(0.0)
        .on_press(|_s: &mut State| {})
        .child(browser_header(state, panel_w, &page_label))
        .child(hairline(divider(), 1.0))
        .child(browser_address_row(state))
        .then_if(ui.find_open, |el| {
            el.child(hairline(divider(), 1.0))
                .child(browser_find_row(state, panel_w))
        })
        .child(hairline(divider(), 1.0))
        .child(browser_main_row(state, width, height, &page_label))
        .child(hairline(divider(), 1.0))
        .child(browser_footer(state));
    let scrim_el = scrim(
        "browser.scrim",
        &tr("browser.close_panel"),
        width,
        height,
        SHEET_SCRIM_ALPHA,
        |s: &mut State| s.browser_close_panel(),
    );
    Some(
        overlay_root(width, height)
            .key("browser.overlay")
            .child(scrim_el)
            .child(panel),
    )
}

fn status_color(state: &State) -> Color {
    match &state.browser().status {
        lumen_integrations::browser::BrowserStatus::Connected { .. } => green(),
        lumen_integrations::browser::BrowserStatus::Recovered { .. } => yellow(),
        lumen_integrations::browser::BrowserStatus::Disconnected { .. } => red(),
        lumen_integrations::browser::BrowserStatus::Unavailable { .. } => dim(),
    }
}

fn browser_header(state: &State, panel_w: f32, page_label: &str) -> El {
    let ui = state.browser();
    let device = ui
        .device
        .map(|id| tr_args("browser.device", &[("id", Arg::Str(id))]))
        .unwrap_or_else(|| tr("browser.desktop"));
    let device_w = (text_width_px(&device, FS_CAPTION, false) + 1.0).ceil();
    let show_device = panel_w >= 560.0;
    let gaps = if show_device { 6.0 } else { 5.0 } * 8.0;
    let fixed = 24.0 + 18.0 + 6.0 + 26.0 + gaps + if show_device { device_w } else { 0.0 };
    let text_budget = (panel_w - fixed).max(60.0);
    let title_budget = (text_budget * 0.42).clamp(30.0, 360.0).floor();
    let status_budget = (text_budget - title_budget).max(40.0).floor();
    let status_text = fit_text(&ui.status.describe(), FS_CAPTION, status_budget, false);
    let title = fit_text(page_label, FS_LABEL, title_budget, true);
    let mut header = row()
        .key("browser.header")
        .size(Size::Grow(1.0), Size::Fixed(HEADER_H))
        .fill(t().sidebar)
        .padding(edges(16.0, 0.0, 12.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(favicon_tile(&ui.favicon_letter(), 18.0))
        .child(
            El::text(title, FS_LABEL, fg_text())
                .key("browser.header.title")
                .semibold()
                .size(Size::Fixed(title_budget), Size::Fixed(18.0)),
        )
        .child(dot(status_color(state)))
        .child(
            El::text(
                status_text,
                FS_CAPTION,
                if ui.status.is_connected() {
                    fg_body()
                } else {
                    muted()
                },
            )
            .key("browser.header.status")
            .size(Size::Fixed(status_budget), Size::Fixed(16.0)),
        )
        .child(spacer());
    if show_device {
        header = header.child(
            El::text(device, FS_CAPTION, muted())
                .key("browser.header.device")
                .size(Size::Fixed(device_w), Size::Fixed(16.0)),
        );
    }
    header.child(
        icon_button(
            state,
            AppIcon::Close,
            "browser.close",
            &tr("browser.close_panel"),
            14.0,
            muted(),
        )
        .on_press(|s: &mut State| s.browser_close_panel()),
    )
}

fn browser_address_row(state: &State) -> El {
    let ui = state.browser();
    let back_color = if ui.page.can_back { fg_text() } else { dim() };
    let forward_color = if ui.page.can_forward {
        fg_text()
    } else {
        dim()
    };
    let input_fill = over(t().input, canvas());
    let input = El::text_input("browser.address", ui.address.clone(), FS_BODY, fg_text())
        .placeholder(tr("browser.enter_url"))
        .fill(input_fill)
        .border(over(t().border, input_fill), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(12.0, 0.0, 12.0, 0.0))
        .on_input(|s: &mut State, text: &str| s.browser_set_address(text))
        .on_submit(|s: &mut State, text: &str| s.browser_submit_address(text));
    row()
        .key("browser.address.row")
        .size(Size::Grow(1.0), Size::Fixed(ADDRESS_H))
        .fill(canvas())
        .padding(edges(12.0, 0.0, 12.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .child(
            icon_button(
                state,
                AppIcon::ArrowLeft,
                "browser.back",
                &tr("browser.back"),
                14.0,
                back_color,
            )
            .on_press(|s: &mut State| s.browser_back()),
        )
        .child(
            icon_button(
                state,
                AppIcon::ArrowRight,
                "browser.forward",
                &tr("browser.forward"),
                14.0,
                forward_color,
            )
            .on_press(|s: &mut State| s.browser_forward()),
        )
        .child(
            icon_button(
                state,
                if ui.page.loading {
                    AppIcon::Stop
                } else {
                    AppIcon::Refresh
                },
                "browser.reload_stop",
                ui.primary_load_label(),
                14.0,
                fg_body(),
            )
            .on_press(|s: &mut State| s.browser_toggle_load()),
        )
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(30.0))
                .align(Align::Center)
                .child(input),
        )
        .child(
            small_button(state, &tr("browser.go"), "browser.go", 40.0).on_press(|s: &mut State| {
                let address = s.browser().address.clone();
                s.browser_submit_address(&address);
            }),
        )
        .child(
            row()
                .button("browser.find.open", tr("browser.find_in_page"))
                .size(Size::Fixed(46.0), Size::Fixed(26.0))
                .fill(if ui.find_open {
                    fg_u8(ALPHA_HOVER)
                } else if is_hovered(state, "browser.find.open") {
                    fg_u8(ALPHA_ROW_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .center()
                .child(El::icon(
                    icons::svg(AppIcon::Search),
                    13.0,
                    if ui.find_open { fg_text() } else { muted() },
                ))
                .on_press(|s: &mut State| {
                    if s.browser().find_open {
                        s.browser_find_close();
                    } else {
                        s.browser_find_open();
                    }
                }),
        )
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
    let non_field_n = if show_summary { 9.0 } else { 8.0 };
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
    let case_hovered = is_hovered(state, "browser.find.case");
    row_el
        .child(find_divider())
        .child(
            row()
                .button("browser.find.case", tr("browser.match_case"))
                .size(Size::Fixed(24.0), Size::Fixed(24.0))
                .fill(if ui.find_case_sensitive {
                    fg_u8(ALPHA_HOVER)
                } else if case_hovered {
                    fg_u8(ALPHA_ROW_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    if ui.find_case_sensitive {
                        accent()
                    } else {
                        Color::TRANSPARENT
                    },
                    1.0,
                )
                .radius(RADIUS_XS)
                .center()
                .child(El::text(
                    "Aa",
                    FS_TINY,
                    if ui.find_case_sensitive {
                        fg_text()
                    } else {
                        muted()
                    },
                ))
                .on_press(|s: &mut State| s.browser_find_toggle_case()),
        )
        .child(find_divider())
        .child(
            icon_button(
                state,
                AppIcon::ArrowUp,
                "browser.find.prev",
                &tr("browser.prev"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| s.browser_find_prev()),
        )
        .child(
            icon_button(
                state,
                AppIcon::ArrowDown,
                "browser.find.next",
                &tr("browser.next"),
                12.0,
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
                12.0,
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
    let body_h = (panel_h - HEADER_H - ADDRESS_H - FOOTER_H - 3.0 - find_extra).max(160.0);
    let page_w = (panel_w - TABS_W).max(240.0);
    let (_, _, viewport_w, viewport_h) = state.browser_viewport_rect(width, height);
    row()
        .key("browser.main")
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .fill(canvas())
        .gap(0.0)
        .child(browser_tabs(state, body_h))
        .child(hairline_vertical(body_h))
        .child(
            col()
                .size(Size::Fixed(page_w), Size::Fixed(body_h))
                .clip()
                .child(browser_viewport(state, viewport_w, viewport_h, page_label))
                .child(hairline(divider(), 1.0))
                .child(browser_logs(state, page_w, LOGS_H)),
        )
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
        .child(
            icon_button(
                state,
                AppIcon::Refresh,
                "browser.tabs.refresh",
                &tr("browser.refresh_pages"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| s.browser_refresh()),
        );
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
        let title = fit_text(title, FS_SMALL, TABS_W - 24.0, active);
        let url = fit_middle(&target.url, FS_TINY, TABS_W - 24.0);
        let id = target.id.clone();
        let letter = ui.favicon_letter_for(&target.title, &target.url);
        tabs = tabs.child(
            col()
                .button(
                    key,
                    tr_args("browser.switch_page", &[("title", Arg::Str(&title))]),
                )
                .size(Size::Fixed(TABS_W), Size::Fixed(row_h))
                .fill(if active {
                    fg_u8(ALPHA_HOVER)
                } else if hovered {
                    fg_u8(ALPHA_ROW_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .padding(edges(12.0, 4.0, 12.0, 4.0))
                .gap(1.0)
                .on_press(move |s: &mut State| s.browser_select_tab(&id))
                .child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(16.0))
                        .gap(5.0)
                        .align(Align::Center)
                        .child(favicon_tile(&letter, 14.0))
                        .child(
                            El::text(title, FS_SMALL, if active { fg_text() } else { fg_body() })
                                .medium()
                                .size(Size::Grow(1.0), Size::Fixed(16.0)),
                        ),
                )
                .child(El::text(url, FS_TINY, muted()).size(Size::Grow(1.0), Size::Fixed(16.0))),
        );
    }
    tabs
}

fn browser_viewport(state: &State, width: f32, height: f32, page_label: &str) -> El {
    let ui = state.browser();
    let image = decoded_live_frame(ui)
        .or_else(|| ui.screenshot_png.as_deref().and_then(decoded_screenshot));
    let failed = !ui.page.loading && !ui.status.is_connected() && !ui.page.url.trim().is_empty();
    let content = if failed {
        let reason = fit_text(
            &ui.status.describe(),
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
                    .fill(over(Color::rgba(red().r, red().g, red().b, 30), canvas()))
                    .border(
                        over(Color::rgba(red().r, red().g, red().b, 130), canvas()),
                        1.0,
                    )
                    .radius(RADIUS_MD)
                    .center()
                    .child(El::icon(icons::svg(AppIcon::Globe), 18.0, red())),
            )
            .child(
                El::text("Page unavailable", FS_LABEL, fg_text()) // i18n-ignore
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
                small_button(state, &tr("browser.refresh"), "browser.error.retry", 84.0)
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
        .clip()
        .child(content);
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
                .size(Size::Fixed(width.clamp(80.0, 360.0)), Size::Fixed(24.0))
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
                .border(accent(), 1.0)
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
        let label = download.label();
        let shown = fit_text(&label, FS_TINY, (width - 92.0).max(80.0), false);
        let banner_y = (height - if notice_present { 60.0 } else { 32.0 }).max(10.0);
        view = view.child(
            row()
                .key("browser.download")
                .size(Size::Fixed(width.clamp(80.0, 440.0)), Size::Fixed(24.0))
                .absolute(10.0, banner_y)
                .fill(t().sidebar)
                .border(accent(), 1.0)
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
                        56.0,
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
                .size(Size::Fixed(width.clamp(80.0, 440.0)), Size::Fixed(22.0))
                .absolute(10.0, (height - 32.0).max(10.0))
                .fill(t().sidebar)
                .border(divider(), 1.0)
                .radius(RADIUS_SM)
                .padding(edges(8.0, 0.0, 8.0, 0.0))
                .align(Align::Center)
                .child(El::text(shown, FS_TINY, muted())),
        );
    }
    view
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
    row()
        .button(key, label)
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
                fit_text(line, FS_TINY, (width - 24.0).max(60.0), false),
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

fn browser_footer(state: &State) -> El {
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
    for (id, label) in presets_iter {
        let width = (text_width_px(label, FS_CAPTION, false) + 20.0)
            .clamp(56.0, 160.0)
            .ceil();
        let active = if id == "off" {
            ui.device.is_none()
        } else {
            ui.device == Some(id)
        };
        let key = format!("browser.device.{id}");
        let hovered = is_hovered(state, &key);
        let preset_id = id.to_owned();
        presets = presets.child(
            row()
                .button(
                    key,
                    tr_args("browser.emulate", &[("label", Arg::Str(label))]),
                )
                .size(Size::Fixed(width), Size::Fixed(24.0))
                .fill(if active {
                    fg_u8(ALPHA_HOVER)
                } else if hovered {
                    fg_u8(ALPHA_ROW_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .border(if active { accent() } else { Color::TRANSPARENT }, 1.0)
                .radius(RADIUS_SM)
                .center()
                .child(El::text(
                    label,
                    FS_CAPTION,
                    if active { fg_text() } else { muted() },
                ))
                .on_press(move |s: &mut State| {
                    if preset_id == "off" {
                        s.browser_emulate(None);
                    } else {
                        s.browser_emulate(Some(&preset_id));
                    }
                }),
        );
    }
    let mut actions = row()
        .key("browser.actions")
        .size(Size::Grow(1.0), Size::Fixed(28.0))
        .gap(4.0)
        .align(Align::Center);
    for (label, key, width_floor, action) in [
        (
            tr("browser.clear_cookies"),
            "browser.clear.cookies",
            56.0,
            BrowserClearKind::Cookies,
        ),
        (
            tr("browser.clear_storage"),
            "browser.clear.storage",
            56.0,
            BrowserClearKind::Storage,
        ),
        (
            tr("browser.clear_cache"),
            "browser.clear.cache",
            56.0,
            BrowserClearKind::Cache,
        ),
    ] {
        let width = (text_width_px(&label, FS_SMALL, false) + 16.0)
            .max(width_floor)
            .ceil();
        actions = actions.child(
            small_button(state, &label, key, width)
                .on_press(move |s: &mut State| s.browser_clear_data(action)),
        );
    }
    for (label, key, press) in [
        (
            tr("browser.screenshot"),
            "browser.shot.save",
            State::browser_screenshot as fn(&mut State),
        ),
        (
            tr("browser.copy_png"),
            "browser.shot.clip",
            State::browser_screenshot_clipboard as fn(&mut State),
        ),
        (
            tr("browser.refresh"),
            "browser.refresh",
            State::browser_refresh as fn(&mut State),
        ),
    ] {
        let width = (text_width_px(&label, FS_SMALL, false) + 16.0)
            .max(56.0)
            .ceil();
        actions = actions
            .child(small_button(state, &label, key, width).on_press(move |s: &mut State| press(s)));
    }
    col()
        .key("browser.footer")
        .size(Size::Grow(1.0), Size::Fixed(FOOTER_H))
        .fill(canvas())
        .padding(edges(12.0, 4.0, 12.0, 4.0))
        .gap(4.0)
        .child(presets)
        .child(actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::view;
    use lumen_framework::{Env, Runtime};

    fn temp_state(label: &str) -> (State, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "lumen-browser-view-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&dir);
        (State::new_with_data_dir(dir.join("data")), dir)
    }

    #[test]
    fn closed_panel_renders_nothing_and_open_panel_exposes_controls() {
        let (state, dir) = temp_state("panel");
        let mut runtime = Runtime::new(state, view, (1440.0, 900.0), Env::default());
        runtime.frame(0.0);
        let closed = runtime.tree_text().to_owned();
        assert!(!closed.contains("key=browser.panel"), "{closed}");
        drop(runtime);
        let (mut state, dir2) = temp_state("panel-open");
        state.browser_show_panel();
        let mut runtime = Runtime::new(state, view, (1440.0, 900.0), Env::default());
        runtime.frame(0.0);
        let open = runtime.tree_text().to_owned();
        for key in [
            "key=browser.panel",
            "key=browser.scrim",
            "key=browser.address",
            "key=browser.back",
            "key=browser.forward",
            "key=browser.reload_stop",
            "key=browser.go",
            "key=browser.tabs",
            "key=browser.logs",
            "key=browser.footer",
            "key=browser.clear.cookies",
            "key=browser.clear.storage",
            "key=browser.shot.save",
            "key=browser.shot.clip",
        ] {
            assert!(open.contains(key), "missing {key} in {open}");
        }
        assert!(open.contains("key=browser.device.iphone-15"), "{open}");
        drop(runtime);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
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

    #[test]
    fn find_bar_and_tab_rows_render_from_state() -> Result<(), String> {
        let (state, dir) = temp_state("tabs");
        let mut state = state;
        state.browser_show_panel();
        state.browser_find_open();
        state.browser_set_address("https://app.test/dashboard");
        state.browser_set_pages(
            vec![lumen_integrations::browser::PageTarget {
                id: "T1".into(),
                url: "https://app.test/dashboard".into(),
                title: "Dashboard".into(),
                ws_url: "ws://127.0.0.1:9222/devtools/page/T1".into(),
            }],
            Some("T1".into()),
        );
        let mut runtime = Runtime::new(state, view, (1440.0, 900.0), Env::default());
        runtime.frame(0.0);
        let text = runtime.tree_text().to_owned();
        assert!(text.contains("key=browser.find"), "{text}");
        assert!(text.contains("key=browser.find.prev"), "{text}");
        assert!(text.contains("key=browser.find.next"), "{text}");
        assert!(text.contains("key=browser.tab.0"), "{text}");
        assert!(text.contains("Dashboard"), "{text}");
        drop(runtime);
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }
    #[test]
    fn live_snapshot_renders_favicon_progress_download_and_preedit() {
        let (mut state, dir) = temp_state("live-ui");
        state.handle_resize(1440.0, 900.0);
        state.browser_seed_live_for_tests(lumen_integrations::browser::LiveSnapshot {
            revision: 3,
            status: lumen_integrations::browser::BrowserStatus::Connected { port: 9222 },
            url: "https://docs.test/guide".into(),
            title: "Docs".into(),
            loading: true,
            progress: 0.42,
            can_back: true,
            downloads: vec![lumen_integrations::browser::DownloadNotice {
                guid: "d1".into(),
                filename: "report.pdf".into(),
                state: lumen_integrations::browser::DownloadState::InProgress,
                received_bytes: 5,
                total_bytes: Some(10),
            }],
            cursor: lumen_integrations::browser::PageCursor::Text,
            preedit: "ㅎ".into(),
            notice: Some("Live stream attached".into()),
            ..lumen_integrations::browser::LiveSnapshot::default()
        });
        let mut runtime = Runtime::new(state, view, (1440.0, 900.0), Env::default());
        runtime.frame(0.0);
        let text = runtime.tree_text().to_owned();
        for key in [
            "key=browser.panel",
            "key=browser.viewport",
            "key=browser.progress",
            "key=browser.loading",
            "key=browser.download",
            "key=browser.download.dismiss",
            "key=browser.preedit",
            "key=browser.notice",
        ] {
            assert!(text.contains(key), "missing {key} in {text}");
        }
        assert!(text.contains("Downloading report.pdf · 50%"), "{text}");
        assert!(text.contains("Composition: ㅎ"), "{text}");
        assert!(text.contains("Loading… 42%"), "{text}");
        assert!(text.contains("Docs"), "{text}");
        drop(runtime);
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn error_and_empty_states_render_with_retry_control() {
        let (mut state, dir) = temp_state("error-ui");
        state.handle_resize(1440.0, 900.0);
        state.browser_seed_live_for_tests(lumen_integrations::browser::LiveSnapshot {
            revision: 2,
            status: lumen_integrations::browser::BrowserStatus::Disconnected {
                port: Some(9222),
                reason: "The browser closed the connection".into(),
            },
            url: "https://docs.test/guide".into(),
            title: "Docs".into(),
            loading: false,
            ..lumen_integrations::browser::LiveSnapshot::default()
        });
        state.browser_set_address("https://docs.test/guide");
        let mut runtime = Runtime::new(state, view, (1440.0, 900.0), Env::default());
        runtime.frame(0.0);
        let text = runtime.tree_text().to_owned();
        for key in [
            "key=browser.error",
            "key=browser.error.retry",
            "page unavailable",
        ] {
            assert!(text.to_lowercase().contains(key), "missing {key} in {text}");
        }
        assert!(text.contains("The browser closed the connection"), "{text}");
        drop(runtime);

        let (mut state, dir2) = temp_state("empty-ui");
        state.handle_resize(1440.0, 900.0);
        state.browser_show_panel();
        let mut runtime = Runtime::new(state, view, (1440.0, 900.0), Env::default());
        runtime.frame(0.0);
        let text = runtime.tree_text().to_owned();
        assert!(text.contains("key=browser.empty"), "{text}");
        assert!(text.contains("key=browser.address"), "{text}");
        assert!(text.contains("Use the address bar"), "{text}");
        drop(runtime);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }
}
