//! The page itself and load failures.

use super::*;
use crate::view::theme::{
    ALPHA_SOFT, CONTROL, CONTROL_COMPACT, CONTROL_INNER, FS_CAPTION, FS_SMALL, FS_TITLE, ICON_LG,
    LINE_H_BODY, LINE_H_SMALL, LINE_H_TITLE, RADIUS_MD, RADIUS_PILL, RADIUS_SM, RADIUS_XS,
    ROW_DETAIL_H, SPACE_2XL, SPACE_3XL, SPACE_MD, SPACE_SM, SPACE_XS, accent, dim, edges, fg_body,
    muted, red, wash,
};

pub(super) fn browser_viewport(state: &State, width: f32, height: f32, page_label: &str) -> El {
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
    let content = viewport_content(state, width, height, page_label);
    let cursor_role = ui.cursor.role();
    let mut view = col()
        .key("browser.viewport")
        .role(cursor_role)
        .label(tr("browser.browser_page"))
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(canvas())
        .clip();
    // One status line at the foot. While a page loads, "Loading <address>" only repeats the
    // address bar, the progress line and the centred percentage.
    let note = ui
        .notice
        .as_deref()
        .filter(|note| !note.trim().is_empty())
        .filter(|note| {
            !(ui.page.loading && !ui.address.is_empty() && note.contains(ui.address.as_str()))
        });
    // The download banner floats over the bottom edge: page text must end above it, since
    // text of one layer paints over every fill of that layer.
    view = if ui.download_notice().is_some() {
        let reserve = if note.is_some() { 64.0 } else { 36.0 };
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
    view = foot_notes(state, view, (width, height), note);
    if let Some(cursor) = &ui.agent_cursor {
        view = view.children(agent_cursor_marks(cursor, width, height));
    }
    if let Some(prompt) = &ui.prompt {
        view = view.child(browser_prompt_layer(state, prompt, width, height));
    }
    view
}

/// The page itself, or what stands in for it while there is none.
fn viewport_content(state: &State, width: f32, height: f32, page_label: &str) -> El {
    let ui = state.browser();
    let image = decoded_live_frame(ui)
        .or_else(|| ui.screenshot_png.as_deref().and_then(decoded_screenshot));
    let failed = !ui.page.loading && !ui.status.is_connected() && !ui.page.url.trim().is_empty();
    if ui.prompt.is_some() && image.is_none() {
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
            FS_SMALL,
            (width - 48.0).max(80.0),
            false,
        );
        col()
            .key("browser.error")
            .size(Size::Grow(1.0), Size::Grow(1.0))
            .center()
            .gap(SPACE_MD)
            .padding(edges(SPACE_2XL, 0.0, SPACE_2XL, 0.0))
            .child(
                row()
                    .size(Size::Fixed(ROW_DETAIL_H), Size::Fixed(ROW_DETAIL_H))
                    .fill(over(wash(red(), 30), canvas()))
                    .border(over(wash(red(), 130), canvas()), 1.0)
                    .radius(RADIUS_MD)
                    .center()
                    .child(El::icon(icons::svg(AppIcon::Globe), ICON_LG, red())),
            )
            .child(
                El::text(tr("browser.page_unavailable"), FS_SMALL, fg_text())
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(LINE_H_BODY)),
            )
            .child(
                El::text(
                    fit_text(page_label, FS_SMALL, (width - 48.0).max(80.0), false),
                    FS_SMALL,
                    muted(),
                )
                .fit_content()
                .height(Size::Fixed(16.0)),
            )
            .child(
                El::text(reason, FS_SMALL, muted())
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
            .gap(SPACE_MD)
            .padding(edges(SPACE_2XL, 0.0, SPACE_2XL, 0.0))
            .child(favicon_tile(&letter, 32.0))
            .child(
                El::text(
                    fit_text(page_label, FS_SMALL, (width - 48.0).max(80.0), true),
                    FS_SMALL,
                    fg_body(),
                )
                .fit_content()
                .height(Size::Fixed(LINE_H_BODY)),
            )
            .child(
                El::text(
                    fit_text(&hint, FS_SMALL, (width - 48.0).max(80.0), false),
                    FS_SMALL,
                    muted(),
                )
                .fit_content()
                .height(Size::Fixed(16.0)),
            )
    }
}

/// Composition text, a finished download and the page's notice, stacked at the foot.
fn foot_notes(state: &State, mut view: El, (width, height): (f32, f32), note: Option<&str>) -> El {
    let ui = state.browser();
    // One width and one quiet outline for the notes that stack at the page's foot.
    let banner_w = (width - 20.0).clamp(80.0, 440.0);
    if !ui.preedit.is_empty() {
        let shown = fit_text(
            &tr_args("browser.composition", &[("text", Arg::Str(&ui.preedit))]),
            FS_SMALL,
            (width - 40.0).max(80.0),
            false,
        );
        view = view.child(
            row()
                .key("browser.preedit")
                .size(Size::Fixed(banner_w), Size::Fixed(CONTROL_COMPACT))
                .absolute(
                    10.0,
                    (height
                        - if ui.download_notice().is_some() || note.is_some() {
                            60.0
                        } else {
                            32.0
                        })
                    .max(10.0),
                )
                .fill(t().surface_side)
                .border(over(divider(), canvas()), 1.0)
                .radius(RADIUS_SM)
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .child(El::text(shown, FS_SMALL, fg_body())),
        );
    }
    let notice_present = note.is_some();
    if let Some(download) = ui.download_notice() {
        let label = crate::state::browser_download_text(download);
        let shown = fit_text(&label, FS_CAPTION, (banner_w - 72.0).max(80.0), false);
        let banner_y = (height - if notice_present { 60.0 } else { 32.0 }).max(10.0);
        view = view.child(
            row()
                .key("browser.download")
                .size(Size::Fixed(banner_w), Size::Fixed(CONTROL_COMPACT))
                .absolute(10.0, banner_y)
                .fill(t().surface_side)
                .border(over(divider(), canvas()), 1.0)
                .radius(RADIUS_SM)
                .padding(edges(SPACE_MD, 0.0, SPACE_XS, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(
                    El::text(shown, FS_CAPTION, fg_body())
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                )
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
    if let Some(notice) = note {
        let shown = fit_text(notice, FS_CAPTION, (width - 30.0).max(80.0), false);
        view = view.child(
            row()
                .key("browser.notice")
                .size(Size::Fixed(banner_w), Size::Fixed(CONTROL_COMPACT))
                .absolute(10.0, (height - 32.0).max(10.0))
                .fill(t().surface_side)
                .border(divider(), 1.0)
                .radius(RADIUS_SM)
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .child(El::text(shown, FS_CAPTION, muted())),
        );
    }
    view
}

/// Where the agent is pointing and clicking.
fn agent_cursor_marks(
    cursor: &lumen_integrations::browser::AgentCursor,
    width: f32,
    height: f32,
) -> Vec<El> {
    let mut marks = Vec::new();
    let cx = cursor.x.clamp(0.0, (width - 16.0).max(0.0));
    let cy = cursor.y.clamp(0.0, (height - 20.0).max(0.0));
    marks.push(
        row()
            .key("browser.agent_cursor_glow")
            .size(Size::Fixed(22.0), Size::Fixed(CONTROL))
            .absolute((cx - 4.0).max(0.0), (cy - 4.0).max(0.0))
            .border(accent(), 1.0)
            .radius(RADIUS_SM)
            .flash(crate::view::widgets::enter::browser_agent_glow()),
    );
    marks.push(
        row()
            .key("browser.agent_cursor")
            .size(Size::Fixed(14.0), Size::Fixed(CONTROL_INNER))
            .absolute(cx, cy)
            .fill(accent())
            .border(over(crate::view::brand::white(235), accent()), 2.0)
            .radius(RADIUS_XS),
    );
    let label_w = (text_width_px(&cursor.label, FS_CAPTION, false) + 12.0).clamp(36.0, 140.0);
    let lx = (cx + 16.0).min((width - label_w).max(0.0));
    let ly = (cy + 14.0).min((height - 20.0).max(0.0));
    marks.push(
        row()
            .key("browser.agent_cursor_label")
            .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL))
            .absolute(lx, ly)
            .fill(t().surface_side)
            .border(accent(), 1.0)
            .radius(RADIUS_SM)
            .align(Align::Center)
            .justify(Justify::Center)
            .child(El::text(
                fit_text(&cursor.label, FS_CAPTION, label_w - 8.0, false),
                FS_CAPTION,
                fg_text(),
            )),
    );
    if cursor.pulse > 0 {
        let ring = CONTROL_COMPACT;
        let rx = (cx - ring / 2.0 + 6.0).max(0.0);
        let ry = (cy - ring / 2.0 + 8.0).max(0.0);
        marks.push(
            row()
                .key("browser.agent_cursor_ripple")
                .size(Size::Fixed(ring), Size::Fixed(ring))
                .absolute(rx, ry)
                .border(accent(), 2.0)
                .radius(RADIUS_PILL),
        );
    }
    marks
}

/// Host part of `url` for messages (no scheme, credentials, port or path).
pub(super) fn url_host(url: &str) -> String {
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

pub(super) fn is_local_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "0.0.0.0") || host.ends_with(".localhost")
}

/// Title and description for a failed load.
pub(super) fn load_failure_copy(failure: &LoadFailure) -> (String, String) {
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
pub(super) fn browser_load_failure(state: &State, failure: &LoadFailure, width: f32) -> El {
    let (title, description) = load_failure_copy(failure);
    let text_w = (width - 48.0).clamp(80.0, 560.0);
    let retry = tr("terminal_browser.load.retry");
    let external = tr("terminal_browser.load.open_external");
    let buttons_w = action_button_width(&retry) + action_button_width(&external) + 8.0;
    col()
        .key("browser.error")
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .center()
        .gap(SPACE_MD)
        .padding(edges(SPACE_3XL, 0.0, SPACE_3XL, 0.0))
        .child(
            row()
                .size(Size::Fixed(ROW_DETAIL_H), Size::Fixed(ROW_DETAIL_H))
                .fill(over(wash(red(), 30), canvas()))
                .border(over(wash(red(), 130), canvas()), 1.0)
                .radius(RADIUS_MD)
                .center()
                .child(El::icon(icons::svg(AppIcon::Globe), ICON_LG, red())),
        )
        .child(centered_line(
            &title,
            FS_TITLE,
            text_w,
            true,
            fg_text(),
            LINE_H_TITLE,
        ))
        .child(centered_line(
            &description,
            FS_SMALL,
            text_w,
            false,
            muted(),
            LINE_H_BODY,
        ))
        .child(centered_line(
            &failure.url,
            FS_SMALL,
            text_w,
            false,
            dim(),
            16.0,
        ))
        .child(
            row()
                .gap(SPACE_MD)
                .size(Size::Fixed(buttons_w), Size::Fixed(CONTROL))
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
pub(super) fn centered_line(
    text: &str,
    size: f32,
    max_w: f32,
    medium: bool,
    color: Color,
    height: f32,
) -> El {
    let shown = fit_text(text, size, max_w, medium);
    let width = (text_width_px(&shown, size, medium) + 2.0).min(max_w);
    let line = El::text(shown, size, color).size(Size::Fixed(width), Size::Fixed(height));
    if medium { line.medium() } else { line }
}
