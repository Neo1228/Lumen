//! The console and network drawer and the footer.

use super::*;
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_ROW_HOVER, CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_CAPTION, FS_SMALL,
    ICON_SM, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_XS, accent, dim, edges, fg_body, muted, red,
    yellow,
};

pub(super) fn browser_logs(state: &State, width: f32, height: f32) -> El {
    let ui = state.browser();
    let console_active = ui.log_tab == BrowserLogTab::Console;
    let tab_w = ((width - 18.0 - 48.0 - 24.0 - 4.0 * 4.0 - 4.0) / 2.0).clamp(56.0, 150.0);
    let header = row()
        .key("browser.logs.header")
        .size(Size::Fixed(width), Size::Fixed(CONTROL))
        .fill(t().surface_side)
        .padding(edges(SPACE_LG, 0.0, SPACE_MD, 0.0))
        .gap(SPACE_XS)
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
                ICON_SM,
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

pub(super) fn log_tab_button(
    state: &State,
    key: &str,
    label: &str,
    active: bool,
    width: f32,
) -> El {
    let hovered = is_hovered(state, key);
    let shown = fit_text(label, FS_SMALL, (width - 16.0).max(24.0), active);
    crate::view::widgets::press::Pressable::new(key, label)
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
        .fill(if active {
            fg_u8(ALPHA_HOVER)
        } else if hovered {
            fg_u8(ALPHA_ROW_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM)
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .align(Align::Center)
        .child(El::text(shown, FS_SMALL, if active { fg_text() } else { muted() }).medium())
}

/// How many log rows fit in a log panel `height` tall.
pub(super) fn log_max_rows(height: f32) -> usize {
    (((height - 8.0) / LOG_ROW_H).floor() as usize).max(1)
}

pub(super) fn log_body(lines: Vec<(String, Color)>, width: f32, height: f32, empty: &str) -> El {
    if lines.is_empty() {
        return row()
            .size(Size::Fixed(width), Size::Fixed(height))
            .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, 0.0))
            .child(El::text(empty, FS_SMALL, dim()));
    }
    let mut body = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(SPACE_MD, SPACE_XS, SPACE_MD, 0.0))
        .gap(0.0)
        .clip();
    for (line, color) in &lines {
        body = body.child(
            El::mono(
                crate::view::text::fit_mono_text(line, FS_CAPTION, (width - 32.0).max(24.0)),
                FS_CAPTION,
                *color,
            )
            .size(Size::Grow(1.0), Size::Fixed(LOG_ROW_H)),
        );
    }
    body
}

pub(super) fn console_lines(state: &State, width: f32, height: f32) -> El {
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

pub(super) fn network_lines(state: &State, width: f32, height: f32) -> El {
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

pub(super) fn browser_footer(state: &State, panel_w: f32) -> El {
    let ui = state.browser();
    let mut presets = row()
        .key("browser.devices")
        .size(Size::Grow(1.0), Size::Fixed(CONTROL))
        .gap(SPACE_XS)
        .align(Align::Center);
    let desktop = tr("browser.desktop");
    let presets_iter = std::iter::once(("off", desktop.as_str())).chain(
        lumen_integrations::browser::DEVICE_PRESETS
            .iter()
            .map(|preset| (preset.id, preset.name)),
    );
    let entries: Vec<(&str, String, f32, bool)> = presets_iter
        .map(|(id, name)| {
            let label = lumen_i18n::tr_source(name);
            let width = (text_width_px(&label, FS_SMALL, false) + 20.0)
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
                    .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
                    .border(if active { accent() } else { Color::TRANSPARENT }, 1.0)
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text(label, FS_SMALL, if active { fg_text() } else { muted() })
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
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_LARGE))
        .fill(canvas())
        .padding(edges(SPACE_LG, SPACE_XS, SPACE_LG, SPACE_XS))
        .gap(SPACE_XS)
        .child(presets)
}
