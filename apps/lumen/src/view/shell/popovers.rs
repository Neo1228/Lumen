//! Popovers of the workspace features: the quick-commands menu and the ports panel, plus the
//! quick-commands button of the terminal header.

use crate::icons::{self, AppIcon};
use crate::state::NavOverlay;
use crate::state::i18n::Arg;
use crate::theme_tokens::fg_u8;
use crate::view::chat::metrics::{five_numbers, miss_cost, miss_reason};
use crate::view::dialog_scroll::{Fitted, fit_panel};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, format_tokens, text_width_px, wrap_to_width};
use crate::view::theme::{ALPHA_HALF, ALPHA_TINT, ICON_3XL, RADIUS_CHIP};
use crate::view::theme::{
    FS_3XS, FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, MENU_SCRIM_ALPHA, RADIUS_MD, RADIUS_SM,
    STATUS_H, dim, edges, fg_text, header_surface, muted, over, red,
};
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::widgets::controls::{
    Button, ButtonSize, ButtonSpec, ButtonVariant, IconButtonSpec,
};
use crate::view::widgets::{
    ElExt, fixed_label, fixed_label_medium, fixed_label_semibold, ghost_hover_fill, is_hovered,
    modal_overlay, popover_surface, scrim, spacer,
};

/// The open popover (quick menu or ports panel), if one is.
pub(in crate::view) fn nav_popover_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    match state.nav_overlay() {
        NavOverlay::QuickMenu => Some(super::super::terminal_browser_parts::quick_menu::overlay(
            state, width, height,
        )),
        NavOverlay::Ports => Some(ports_panel(state, width, height)),
        NavOverlay::Usage => Some(usage_panel(state, width, height)),
        NavOverlay::NewTab => Some(super::new_tab::new_tab_popover(state, width, height)),
        NavOverlay::Caffeinate => Some(caffeinate_panel(state, width, height)),
        NavOverlay::Accounts => Some(accounts_panel(state, width, height)),
        NavOverlay::Attention => Some(attention_panel(state, width, height)),
        NavOverlay::Resources => Some(resources_panel(state, width, height)),
        NavOverlay::Ssh => Some(ssh_panel(state, width, height)),
        _ => None,
    }
}

const ROW_H: f32 = 30.0;
const PAD: f32 = 7.0;

fn menu_surface(key: &str) -> El {
    popover_surface(key).clip()
}

/// Leading icon of a saved agent prompt in the quick-commands menu.
pub(in crate::view) fn agent_prompt_icon() -> &'static str {
    nav_icons::SPARKLE
}

/// A popover panel at an explicit position over a scrim.
fn dialog_menu_frame(
    scrim_key: &str,
    body: El,
    (left, top, panel_w, panel_h): (f32, f32, f32, f32),
    (width, height): (f32, f32),
) -> El {
    let scrim_el = scrim(
        scrim_key,
        &tr("shell.popovers.close_menu"),
        width,
        height,
        MENU_SCRIM_ALPHA,
        |s: &mut State| s.close_nav_overlay(),
    );
    let panel = body
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top);
    modal_overlay(width, height, scrim_el, panel)
}

// ---- ports -----------------------------------------------------------------------------------

/// The Ports modal is 340px wide, like the forward form it opens.
const PORTS_W: f32 = super::super::terminal_browser_parts::ports_dialogs::W;
const PORTS_ROWS_MAX: usize = 8;
/// Three-line row: `:port` + process, address, owning workspace.
const PORT_ROW_H: f32 = 52.0;
/// Two-line row of a forward.
const FORWARD_ROW_H: f32 = 40.0;
const PORT_SECTION_H: f32 = 22.0;
const PORTS_EMPTY_H: f32 = 96.0;
const PORTS_HEADER_H: f32 = 30.0;
/// Gap above and height of the footer button.
const PORTS_FOOT_H: f32 = 8.0 + 28.0;

/// A 24px icon button revealed with its row.
fn port_action(key: String, label: String, svg: &'static str, reveal: bool, hot: Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .radius(RADIUS_SM)
        .center()
        .child(El::icon(
            svg,
            ICON_MD,
            if reveal { hot } else { Color::TRANSPARENT },
        ))
}

/// The ports modal: a centred 340px panel over a scrim. A details or forward dialog replaces the
/// list while one is open.
fn ports_panel(state: &State, width: f32, height: f32) -> El {
    if let Some(dialog) = state.ports_dialog() {
        return super::super::terminal_browser_parts::ports_dialogs::overlay(
            state, dialog, width, height,
        );
    }
    let ports = state.ports_view();
    let forwards = state.port_forwards();
    let panel_w = PORTS_W.min(width - 16.0);
    let inner = panel_w - 2.0 * (PAD + 1.0);
    let cursor = state.ports_cursor().min(ports.len().saturating_sub(1));
    let forward_h = if forwards.is_empty() {
        0.0
    } else {
        PORT_SECTION_H + FORWARD_ROW_H * forwards.len() as f32
    };
    // Ports detected on connected hosts, one click each to forward.
    let (remote_rows, remote_h) = remote_port_rows(state, inner);
    let forward_h = forward_h + remote_h;
    // Rows that fit: the modal keeps 32px above and below.
    let chrome =
        2.0 * (PAD + 1.0) + PORTS_HEADER_H + PORTS_FOOT_H + 2.0 * PORT_SECTION_H + forward_h;
    let fit = ((height - 64.0 - chrome) / PORT_ROW_H).floor().max(1.0) as usize;
    let rows_max = PORTS_ROWS_MAX.min(fit);
    let first = cursor.saturating_sub(rows_max - 1);
    let shown: Vec<_> = ports
        .iter()
        .enumerate()
        .skip(first)
        .take(rows_max)
        .collect();
    // Section headers start each run of rows that share the "active workspace" flag.
    let section_count = shown
        .iter()
        .enumerate()
        .filter(|(at, (_, port))| *at == 0 || shown[*at - 1].1.current != port.current)
        .count();
    let empty = shown.is_empty() && forwards.is_empty() && remote_rows.is_empty();
    let body_h = if empty {
        PORTS_EMPTY_H
    } else {
        PORT_ROW_H * shown.len() as f32 + PORT_SECTION_H * section_count as f32 + forward_h
    };
    let panel_h = 2.0 * (PAD + 1.0) + PORTS_HEADER_H + body_h + PORTS_FOOT_H + 2.0;
    let refresh_label = tr("terminal_browser.ports.act_refresh");
    let mut menu = menu_surface("ports.panel")
        .role("dialog")
        .label(tr("shell.popovers.ports"))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(PORTS_HEADER_H))
                .padding(Edges::xy(8.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &tr("shell.popovers.ports").to_uppercase(),
                    FS_TINY,
                    muted(),
                    16.0,
                ))
                .child(spacer())
                .child(fixed_label(
                    &tr_args(
                        "shell.popovers.listening",
                        &[("n", Arg::Usize(ports.len()))],
                    ),
                    FS_TINY,
                    dim(),
                    16.0,
                ))
                .child(
                    port_action(
                        "ports.refresh".to_owned(),
                        refresh_label,
                        icons::svg(AppIcon::Refresh),
                        true,
                        muted(),
                    )
                    .hover_wash(state)
                    .on_press(|s: &mut State| s.refresh_ports()),
                ),
        );
    if empty {
        menu = menu.child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(PORTS_EMPTY_H))
                .gap(8.0)
                .center()
                .child(El::icon(
                    icons::svg(AppIcon::Server),
                    ICON_3XL,
                    over(fg_u8(ALPHA_HALF), t().card),
                ))
                .child(fixed_label(
                    &tr("terminal_browser.ports.empty"),
                    FS_BODY,
                    muted(),
                    18.0,
                )),
        );
    }
    let section = |title: String| {
        row()
            .size(Size::Grow(1.0), Size::Fixed(PORT_SECTION_H))
            .padding(Edges::xy(8.0, 0.0))
            .align(Align::Center)
            .child(fixed_label_semibold(
                &fit_text(&title.to_uppercase(), FS_3XS, inner - 16.0, true),
                FS_3XS,
                dim(),
                14.0,
            ))
    };
    if !forwards.is_empty() {
        menu = menu.child(section(tr("terminal_browser.ports.forwarded")));
    }
    for entry in forwards {
        let id = entry.id;
        let open_key = format!("ports.fwd.open.{id}");
        let edit_key = format!("ports.fwd.edit.{id}");
        let remove_key = format!("ports.fwd.remove.{id}");
        let reveal = is_hovered(state, &open_key)
            || is_hovered(state, &edit_key)
            || is_hovered(state, &remove_key);
        let text_w = (inner - 4.0 - 13.0 - 10.0 - 3.0 * 24.0 - 6.0 - 8.0).max(40.0);
        let head = format!(
            "localhost:{} → {}:{}", // i18n-ignore
            entry.local_port, entry.remote_host, entry.remote_port
        );
        let sub = if entry.label.is_empty() {
            tr_args(
                "terminal_browser.ports.fwd_via",
                &[("host", Arg::Str(&entry.host))],
            )
        } else {
            format!("{} · {}", entry.label, entry.host)
        };
        menu = menu.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(FORWARD_ROW_H))
                .radius(RADIUS_MD)
                .padding(Edges::xy(2.0, 0.0))
                .gap(2.0)
                .align(Align::Center)
                .fill(if reveal {
                    fg_u8(ALPHA_TINT)
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(FORWARD_ROW_H - 4.0))
                        .padding(Edges::xy(6.0, 0.0))
                        .gap(10.0)
                        .align(Align::Center)
                        .child(El::icon(icons::svg(AppIcon::Plug), ICON_MD, muted()))
                        .child(
                            col()
                                .size(Size::Grow(1.0), Size::Fixed(FORWARD_ROW_H - 8.0))
                                .child(fixed_label_semibold(
                                    &fit_text(&head, FS_SMALL, text_w, true),
                                    FS_SMALL,
                                    fg_text(),
                                    16.0,
                                ))
                                .child(fixed_label(
                                    &fit_text(&sub, FS_TINY, text_w, false),
                                    FS_TINY,
                                    dim(),
                                    15.0,
                                )),
                        ),
                )
                .child(
                    port_action(
                        open_key,
                        tr("terminal_browser.ports.act_open"),
                        nav_icons::EXTERNAL_LINK,
                        reveal,
                        muted(),
                    )
                    .hover_wash(state)
                    .on_press(move |s: &mut State| s.ports_open_forward_url(id)),
                )
                .child(
                    port_action(
                        edit_key,
                        tr("terminal_browser.ports.act_edit"),
                        icons::svg(AppIcon::Pencil),
                        reveal,
                        muted(),
                    )
                    .hover_wash(state)
                    .on_press(move |s: &mut State| s.ports_edit_forward(id)),
                )
                .child(
                    port_action(
                        remove_key,
                        tr("terminal_browser.ports.act_remove"),
                        icons::svg(AppIcon::Close),
                        reveal,
                        red(),
                    )
                    .hover_wash(state)
                    .on_press(move |s: &mut State| s.ports_remove_forward(id)),
                ),
        );
    }
    for child in remote_rows {
        menu = menu.child(child);
    }
    let mut previous: Option<bool> = None;
    for (index, port) in shown {
        if previous != Some(port.current) {
            previous = Some(port.current);
            menu = menu.child(section(if port.current {
                tr("terminal_browser.ports.active")
            } else {
                tr("terminal_browser.ports.other")
            }));
        }
        let port_number = port.port;
        let label = format!(":{}", port.port);
        let highlighted = cursor == index;
        let open_key = format!("ports.open.{index}");
        let openbtn_key = format!("ports.openbtn.{index}");
        let copy_key = format!("ports.copy.{index}");
        let kill_key = format!("ports.kill.{index}");
        // Actions appear on hover, keyboard highlight or focus, like the reference's group hover.
        // These listen on this computer, so there is nothing to forward.
        let reveal = highlighted
            || [&open_key, &openbtn_key, &copy_key, &kill_key]
                .iter()
                .any(|key| is_hovered(state, key));
        let text_w = (inner - 4.0 - 13.0 - 10.0 - 3.0 * 24.0 - 6.0 - 8.0).max(40.0);
        let label_shown = fit_text(&label, FS_SMALL, text_w * 0.4, true);
        let process_shown = fit_text(
            &port.process,
            FS_SMALL,
            (text_w - text_width_px(&label_shown, FS_SMALL, true) - 8.0).max(20.0),
            false,
        );
        let owner = if port.workspace.is_empty() {
            String::new()
        } else {
            fit_text(&port.workspace, FS_3XS, text_w, false)
        };
        let mut text = col()
            .size(Size::Grow(1.0), Size::Fixed(PORT_ROW_H - 8.0))
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(16.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(fixed_label_semibold(
                        &label_shown,
                        FS_SMALL,
                        fg_text(),
                        16.0,
                    ))
                    .child(fixed_label(&process_shown, FS_SMALL, muted(), 16.0)),
            )
            .child(fixed_label(
                &fit_text(&port.address, FS_TINY, text_w, false),
                FS_TINY,
                dim(),
                15.0,
            ));
        if !owner.is_empty() {
            text = text.child(fixed_label(&owner, FS_3XS, dim(), 14.0));
        }
        let address = format!("localhost:{port_number}");
        menu = menu.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(PORT_ROW_H))
                .radius(RADIUS_MD)
                .padding(Edges::xy(2.0, 0.0))
                .gap(2.0)
                .align(Align::Center)
                .fill(if highlighted || reveal {
                    fg_u8(ALPHA_TINT)
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    row()
                        .key(open_key)
                        .role("button")
                        .label(tr_args(
                            "shell.popovers.open_port",
                            &[("port", Arg::Str(&port_number.to_string()))],
                        ))
                        .focusable(true)
                        .size(Size::Grow(1.0), Size::Fixed(PORT_ROW_H - 4.0))
                        .radius(RADIUS_MD)
                        .padding(Edges::xy(6.0, 0.0))
                        .gap(10.0)
                        .align(Align::Center)
                        .on_press(move |s: &mut State| s.open_port(port_number))
                        .child(El::icon(icons::svg(AppIcon::Server), ICON_MD, muted()))
                        .child(text),
                )
                .child(
                    port_action(
                        openbtn_key,
                        tr("terminal_browser.ports.act_open"),
                        nav_icons::EXTERNAL_LINK,
                        reveal,
                        muted(),
                    )
                    .hover_wash(state)
                    .on_press(move |s: &mut State| s.open_port(port_number)),
                )
                .child(
                    port_action(
                        copy_key,
                        tr_args(
                            "terminal_browser.ports.act_copy",
                            &[("address", Arg::Str(&address))],
                        ),
                        icons::svg(AppIcon::Copy),
                        reveal,
                        muted(),
                    )
                    .hover_wash(state)
                    .on_press(move |s: &mut State| s.ports_copy_address(port_number)),
                )
                .child(
                    port_action(
                        kill_key,
                        tr("terminal_browser.ports.act_stop"),
                        icons::svg(AppIcon::Trash),
                        reveal,
                        red(),
                    )
                    .hover_wash(state)
                    .on_press(move |s: &mut State| s.kill_port(port_number)),
                ),
        );
    }
    let forward_label = tr("terminal_browser.ports.forward");
    menu = menu.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(PORTS_FOOT_H))
            .padding(edges(0.0, 8.0, 0.0, 0.0))
            .align(Align::Center)
            .child(
                row()
                    .key("ports.forward")
                    .role("button")
                    .label(forward_label.clone())
                    .focusable(true)
                    .size(Size::Grow(1.0), Size::Fixed(28.0))
                    .radius(RADIUS_MD)
                    .gap(6.0)
                    .center()
                    .fill(if is_hovered(state, "ports.forward") {
                        fg_u8(ALPHA_TINT)
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(|s: &mut State| s.ports_open_forward(None))
                    .child(El::icon(icons::svg(AppIcon::Plug), ICON_MD, muted()))
                    .child(fixed_label_medium(&forward_label, FS_SMALL, muted(), 16.0)),
            ),
    );
    // A popover of the status bar chip: it sits above its trigger, not mid-window.
    let below = if state.pane_prefs().status_bar_visible {
        state.status_bar_h()
    } else {
        0.0
    };
    let panel = menu
        .role("dialog")
        .label(tr("shell.popovers.ports"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .shadow(lumen_framework::Shadow::dialog(t().dark))
        .absolute(
            (width - panel_w - 8.0).max(8.0),
            (height - below - panel_h - 4.0).max(8.0),
        );
    let scrim = scrim(
        "ports.scrim",
        &tr("common.close_dialog"),
        width,
        height,
        0,
        |s: &mut State| s.close_nav_overlay(),
    );
    modal_overlay(width, height, scrim, panel)
}

/// Most detected remote ports listed; the rest are counted.
const REMOTE_PORT_ROWS: usize = 6;
const REMOTE_PORT_ROW_H: f32 = 28.0;

/// A section per connected host with its listening ports, each with one-click forwarding, and
/// the height they take.
fn remote_port_rows(state: &State, inner: f32) -> (Vec<El>, f32) {
    let mut rows = Vec::new();
    let mut height = 0.0;
    let mut room = REMOTE_PORT_ROWS;
    for host in state.remote_ports_view() {
        let title = tr_args(
            "terminal_browser.ports.on_host",
            &[("host", Arg::Str(&host.label))],
        );
        rows.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(PORT_SECTION_H))
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &fit_text(&title.to_uppercase(), FS_3XS, inner - 16.0, true),
                    FS_3XS,
                    dim(),
                    14.0,
                )),
        );
        height += PORT_SECTION_H;
        let index = host.host;
        let shown = host.ports.len().min(room);
        room -= shown;
        for port in host.ports.iter().take(shown) {
            let number = port.port;
            let key = format!("ports.remote.{index}.{number}");
            let address = format!(":{number}"); // i18n-ignore
            let address_w = text_width_px(&address, FS_SMALL, false).ceil() + 2.0;
            rows.push(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(REMOTE_PORT_ROW_H))
                    .padding(edges(8.0, 0.0, 2.0, 0.0))
                    .gap(10.0)
                    .align(Align::Center)
                    .child(El::icon(icons::svg(AppIcon::Server), ICON_MD, muted()))
                    .child(
                        row()
                            .size(Size::Grow(1.0), Size::Fixed(16.0))
                            .gap(8.0)
                            .child(fixed_label(&address, FS_SMALL, fg_text(), 16.0))
                            .child(fixed_label(
                                &fit_text(
                                    &port.process,
                                    FS_SMALL,
                                    (inner - 88.0 - address_w).max(24.0),
                                    false,
                                ),
                                FS_SMALL,
                                fg_text(),
                                16.0,
                            )),
                    )
                    .child(
                        port_action(
                            key,
                            tr("terminal_browser.ports.forward"),
                            icons::svg(AppIcon::Plug),
                            true,
                            muted(),
                        )
                        .hover_wash(state)
                        .on_press(move |s: &mut State| s.remote_forward_port(index, number)),
                    ),
            );
            height += REMOTE_PORT_ROW_H;
        }
        if host.ports.len() > shown {
            rows.push(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(PORT_SECTION_H))
                    .padding(Edges::xy(8.0, 0.0))
                    .align(Align::Center)
                    .child(fixed_label(
                        &tr_args(
                            "terminal_browser.remote.more",
                            &[("n", Arg::Usize(host.ports.len() - shown))],
                        ),
                        FS_TINY,
                        dim(),
                        14.0,
                    )),
            );
            height += PORT_SECTION_H;
        }
    }
    (rows, height)
}

// ---- usage ------------------------------------------------------------------------------------

const USAGE_W: f32 = 440.0;

/// Rounded duration for reset windows: `1h 30m` / `45m` / `<1m`, stable across seconds so
/// snapshots of the same scene stay deterministic.
fn coarse_span(seconds: u64) -> String {
    if seconds < 30 {
        return tr("shell.popovers.span_under_minute");
    }
    let minutes = (seconds + 30) / 60;
    if minutes < 60 {
        format!("{minutes}m")
    } else {
        let (hours, rest) = (minutes / 60, minutes % 60);
        if rest == 0 {
            format!("{hours}h")
        } else {
            tr_args(
                "shell.popovers.span_hours_minutes",
                &[
                    ("hours", Arg::Str(&hours.to_string())),
                    ("rest", Arg::Str(&rest.to_string())),
                ],
            )
        }
    }
}
/// Section caption row height in the usage popover.
const USAGE_GROUP_H: f32 = 24.0;
/// One line of the usage popover: a section caption or a label/value row.
enum UsageLine {
    Section(String),
    Row(String, String, &'static str),
    /// A 0..=100 quota bar under the rate-limit row.
    Bar(u8),
    /// Plan limits are not read yet: the button that turns reading them on.
    OfferLimits,
}

/// The usage popover, anchored above the status bar's usage segment: this session's tokens,
/// cached tokens and spend, then the app totals and the active provider and model.
fn usage_panel(state: &State, width: f32, height: f32) -> El {
    let summary = state.context_summary();
    let total_tokens = state.total_tokens();
    let total_cost = state.total_cost();
    let has_session = summary.session_tokens > 0 || summary.session_cost > 0.0;
    let has_app = total_tokens > 0 || total_cost > 0.0;
    let mut lines: Vec<UsageLine> = Vec::new();
    if !has_session && !has_app {
        lines.push(UsageLine::Row(
            tr("shell.popovers.usage_empty"),
            String::new(),
            "usage.empty",
        ));
    } else {
        if has_session {
            lines.push(UsageLine::Section(tr("shell.popovers.usage_session")));
            lines.push(UsageLine::Row(
                tr("shell.popovers.model"),
                state.model_label(),
                "usage.session.model",
            ));
            lines.push(UsageLine::Row(
                tr("shell.popovers.tokens"),
                format_tokens(summary.session_tokens),
                "usage.session.tokens",
            ));
            let chat = state.chat_usage();
            if chat.parts.total() > 0 {
                let keys = [
                    "usage.session.input",
                    "usage.session.cached",
                    "usage.session.written",
                    "usage.session.output",
                    "usage.session.aux",
                ];
                for ((name, value), key) in five_numbers(chat.parts).into_iter().zip(keys) {
                    if value != "0" {
                        lines.push(UsageLine::Row(name, value, key));
                    }
                }
                if chat.unsplit_tokens > 0 {
                    lines.push(UsageLine::Row(
                        tr("shake.cost.unsplit"),
                        format_tokens(chat.unsplit_tokens),
                        "usage.session.unsplit",
                    ));
                }
            } else if summary.session_cached_tokens > 0 {
                lines.push(UsageLine::Row(
                    tr("shell.popovers.cached_tokens"),
                    format_tokens(summary.session_cached_tokens),
                    "usage.session.cached",
                ));
            }
            lines.push(UsageLine::Row(
                tr("shell.popovers.cost"),
                format!("${:.2}", summary.session_cost),
                "usage.session.cost",
            ));
            if !chat.breaks.is_empty() {
                lines.push(UsageLine::Section(tr("shake.cost.misses")));
                for miss in &chat.breaks {
                    let reason = tr_args(
                        "shake.cost.miss",
                        &[
                            ("reason", Arg::Str(&miss_reason(&miss.cause))),
                            ("count", Arg::Str(&miss.count.to_string())),
                        ],
                    );
                    lines.push(UsageLine::Row(
                        reason,
                        miss_cost(miss).unwrap_or_default(),
                        "usage.session.miss",
                    ));
                }
            }
        }
        if has_app {
            lines.push(UsageLine::Section(tr("shell.popovers.usage_app")));
            lines.push(UsageLine::Row(
                tr("shell.popovers.provider"),
                state.provider_label(),
                "usage.app.provider",
            ));
            lines.push(UsageLine::Row(
                tr("shell.popovers.tokens"),
                format_tokens(total_tokens),
                "usage.app.tokens",
            ));
            lines.push(UsageLine::Row(
                tr("shell.popovers.cost"),
                format!("${:.2}", total_cost),
                "usage.app.cost",
            ));
        }
    }
    // Provider rate-limit / quota readings from the last response headers or limit notice.
    lines.push(UsageLine::Section(tr("shell.status.usage_quota")));
    let mut quota_bar: Option<u8> = None;
    if let Some(headers) = state.provider_headers() {
        if let (Some(remaining), Some(limit)) =
            (headers.rate_limit_remaining, headers.rate_limit_limit)
        {
            let text = tr_args(
                "shell.status.usage_remaining",
                &[
                    ("remaining", Arg::Str(&remaining.to_string())),
                    ("limit", Arg::Str(&limit.to_string())),
                ],
            );
            lines.push(UsageLine::Row(
                tr("shell.popovers.provider"),
                state.provider_label(),
                "usage.quota.provider",
            ));
            lines.push(UsageLine::Row(
                tr("shell.status.usage_quota"),
                text,
                "usage.quota.remaining",
            ));
            if limit > 0 {
                let used = limit.saturating_sub(remaining.min(limit));
                let pct = ((used * 100 + limit / 2) / limit).min(100) as u8;
                quota_bar = Some(pct);
            }
        } else if let Some(remaining) = headers.rate_limit_remaining {
            lines.push(UsageLine::Row(
                tr("shell.status.usage_quota"),
                tr_args(
                    "shell.status.usage_remaining_only",
                    &[("remaining", Arg::Str(&remaining.to_string()))],
                ),
                "usage.quota.remaining",
            ));
        }
        if let Some(reset) = headers.rate_limit_reset {
            let now = lumen_core::timeutil::now_secs();
            if reset > now {
                lines.push(UsageLine::Row(
                    tr("shell.status.usage_reset_label"),
                    coarse_span(reset - now),
                    "usage.quota.reset",
                ));
            }
        }
        if let Some(retry) = headers.retry_after_secs {
            lines.push(UsageLine::Row(
                tr("shell.status.usage_retry_label"),
                format!("{}s", retry.min(86_400)),
                "usage.quota.retry",
            ));
        }
    } else if let Some(limit) = state.usage_limit() {
        let kind = match limit.kind {
            crate::state::UsageLimitKind::Rate => tr("shell.status.usage_quota"),
            crate::state::UsageLimitKind::Usage => tr("shell.popovers.usage"),
        };
        lines.push(UsageLine::Row(
            kind,
            limit.status.clone(),
            "usage.quota.notice",
        ));
        if let Some(pct) = limit.used_percent {
            quota_bar = Some(pct.min(100));
        }
    } else if let Some(note) = state.accounts_limit_note() {
        lines.push(UsageLine::Row(
            note.kind.to_owned(),
            format!("{} · {}", note.text, note.session),
            "usage.quota.note",
        ));
    } else {
        lines.push(UsageLine::Row(
            tr("shell.status.usage_no_limit"),
            String::new(),
            "usage.quota.none",
        ));
    }
    if let Some(pct) = quota_bar {
        lines.push(UsageLine::Row(
            tr("shell.status.usage_used_unit"),
            tr_args("shell.percent", &[("pct", Arg::Str(&pct.to_string()))]),
            "usage.quota.pct",
        ));
        lines.push(UsageLine::Bar(pct));
    }
    if !state.agent_history_prefs().rate_limit_polling {
        lines.push(UsageLine::OfferLimits);
    }
    let external_limits = state.agent_history_limits();
    if !external_limits.is_empty() {
        lines.push(UsageLine::Section(tr("shell.popovers.external_usage")));
        let now = lumen_core::timeutil::now_secs();
        for limits in external_limits {
            let plan = limits.plan.as_deref().unwrap_or("plan");
            if limits.status == "ok" {
                for window in &limits.windows {
                    lines.push(UsageLine::Row(
                        tr("shell.popovers.provider"),
                        tr_args(
                            "shell.popovers.agent_rate",
                            &[
                                ("provider", Arg::Str(limits.provider.as_str())),
                                ("plan", Arg::Str(plan)),
                                (
                                    "percent",
                                    Arg::Str(&format!("{}", window.used_percent.round() as i64)),
                                ),
                            ],
                        ),
                        "usage.external.rate",
                    ));
                    let pct = window.used_percent.clamp(0.0, 100.0).round() as u8;
                    lines.push(UsageLine::Bar(pct));
                    if let Some(reset) = window.resets_at.filter(|reset| *reset > now) {
                        lines.push(UsageLine::Row(
                            tr("shell.status.usage_reset_label"),
                            tr_args(
                                "shell.popovers.agent_reset",
                                &[("span", Arg::Str(&coarse_span(reset - now)))],
                            ),
                            "usage.external.reset",
                        ));
                    }
                }
            } else if let Some(error) = &limits.error {
                lines.push(UsageLine::Row(
                    limits.provider.clone(),
                    error.clone(),
                    "usage.external.error",
                ));
            }
        }
    }
    let panel_w = USAGE_W.min(width - 16.0);
    let inner = panel_w - 2.0 * (PAD + 1.0);
    // The offer's explanation is read whole, on as many lines as the language needs.
    let note = wrap_to_width(
        &tr("sidebar_home.usage_limits.offer_desc"),
        FS_TINY,
        inner - 16.0,
        false,
    );
    let note_h = 16.0 * note.len().max(1) as f32;
    // Padding, the gap and the 24px button under the note.
    let offer_h = note_h + 36.0;
    let body_h: f32 = lines
        .iter()
        .map(|line| match line {
            UsageLine::Section(_) => USAGE_GROUP_H,
            UsageLine::Row(..) => ROW_H,
            UsageLine::Bar(_) => 14.0,
            UsageLine::OfferLimits => offer_h,
        })
        .sum();
    let panel_h = 2.0 * (PAD + 1.0) + 30.0 + body_h + 2.0;
    let mut menu = menu_surface("usage.panel")
        .role("dialog")
        .label(tr("shell.popovers.usage"))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(30.0))
                .padding(Edges::xy(8.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &tr("shell.popovers.usage"),
                    FS_SMALL,
                    muted(),
                    16.0,
                ))
                .child(spacer())
                .child(fixed_label(
                    &format!("${total_cost:.2}"), // i18n-ignore
                    FS_TINY,
                    dim(),
                    16.0,
                ))
                .child(crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        "usage.close",
                        &tr("shell.popovers.close_menu"),
                        icons::svg(AppIcon::Close),
                    )
                    .icon_size(ICON_SM)
                    .ink(muted())
                    .radius(RADIUS_SM),
                    |s: &mut State| s.close_nav_overlay(),
                )),
        );
    for line in &lines {
        match line {
            UsageLine::Section(title) => {
                menu = menu.child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(USAGE_GROUP_H))
                        .padding(Edges::xy(8.0, 0.0))
                        .align(Align::Center)
                        .child(fixed_label_medium(title, FS_TINY, dim(), 15.0)),
                );
            }
            UsageLine::OfferLimits => {
                let label = tr("sidebar_home.usage_limits.show");
                let mut note_col = col().size(Size::Grow(1.0), Size::Fixed(note_h)).gap(0.0);
                for line in &note {
                    note_col = note_col.child(fixed_label(line, FS_TINY, muted(), 16.0));
                }
                menu = menu.child(
                    col()
                        .key("usage.offer_limits")
                        .size(Size::Grow(1.0), Size::Fixed(offer_h))
                        .padding(Edges::xy(8.0, 2.0))
                        .gap(8.0)
                        .child(note_col)
                        .child(
                            Button::new(
                                ButtonSpec::new("usage.show_limits", &label)
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Md32)
                                    .height(24.0)
                                    .width((inner - 16.0).max(80.0))
                                    .font(FS_TINY)
                                    .radius(RADIUS_SM),
                            )
                            .on_press(|s: &mut State| s.set_agent_history_rate_polling(true))
                            .build(state),
                        ),
                );
            }
            UsageLine::Bar(pct) => {
                let bar_w = inner - 16.0;
                let fill_w = (bar_w * f32::from(*pct) / 100.0).round().max(2.0);
                menu = menu.child(
                    row()
                        .key("usage.quota.bar")
                        .size(Size::Grow(1.0), Size::Fixed(14.0))
                        .padding(Edges::xy(8.0, 0.0))
                        .align(Align::Center)
                        .child(
                            row()
                                .size(Size::Fixed(bar_w), Size::Fixed(6.0))
                                .radius(RADIUS_CHIP)
                                .fill(fg_u8(ALPHA_TINT))
                                .child(
                                    row()
                                        .size(Size::Fixed(fill_w), Size::Fixed(6.0))
                                        .radius(RADIUS_CHIP)
                                        .fill(t().primary),
                                ),
                        ),
                );
            }
            UsageLine::Row(label, value, id) => {
                let line_key = format!("usage.row.{id}");
                let value_w = if value.is_empty() {
                    0.0
                } else {
                    text_width_px(value, FS_CAPTION, true) + 1.0
                };
                let label_w = (inner - 16.0 - value_w - 12.0).max(40.0);
                let label = if value.is_empty() {
                    fit_text(label, FS_BODY, inner - 16.0, false)
                } else {
                    fit_text(label, FS_CAPTION, label_w, false)
                };
                menu = menu.child(
                    row()
                        .key(line_key)
                        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                        .radius(RADIUS_MD)
                        .padding(Edges::xy(8.0, 0.0))
                        .gap(12.0)
                        .align(Align::Center)
                        .child(fixed_label(
                            &label,
                            if value.is_empty() {
                                FS_BODY
                            } else {
                                FS_CAPTION
                            },
                            muted(),
                            if value.is_empty() { 18.0 } else { 16.0 },
                        ))
                        .child(spacer())
                        .then_if(!value.is_empty(), |row_el| {
                            row_el.child(fixed_label(value, FS_CAPTION, fg_text(), 16.0))
                        }),
                );
            }
        }
    }
    let Fitted {
        panel: menu,
        panel_h,
        ..
    } = fit_panel(state, "usage", menu, panel_w, panel_h, height, (1, 0));
    let left = 42.0_f32.min((width - panel_w - 8.0).max(8.0)).round();
    let top = (height - STATUS_H - panel_h - 8.0).max(8.0).round();
    dialog_menu_frame(
        "usage.scrim",
        menu,
        (left, top, panel_w, panel_h),
        (width, height),
    )
}

// ---- terminal header button --------------------------------------------------------------------

/// The terminal header's quick-commands split button: a Run segment for the most recent
/// command in this workspace and a chevron that opens the grouped menu.
pub(in crate::view) fn quick_commands_button(state: &State, key_prefix: &str) -> El {
    let menu_key = format!("{key_prefix}terminal.quick");
    let run_key = format!("{key_prefix}terminal.quick_run");
    let menu_hovered = is_hovered(state, &menu_key);
    let run_hovered = is_hovered(state, &run_key);
    let recent = state
        .visible_quick_commands()
        .into_iter()
        .max_by_key(|(_, command)| {
            (
                command.scope == crate::state::QuickScope::Workspace,
                command.new_tab,
            )
        })
        .map(|(index, command)| (index, command.label.clone()));
    let label = recent.as_ref().map_or_else(
        || tr("shell.popovers.quick_run"),
        |(_, label)| fit_text(label, FS_SMALL, 88.0, true),
    );
    let mut run = crate::view::widgets::press::Pressable::new(
        run_key.clone(),
        tr("shell.popovers.quick_run_aria"),
    )
    .frame(row())
    .size(Size::Fixed(uncounted_run_w()), Size::Fixed(24.0))
    .radius_corners([RADIUS_SM, 0.0, 0.0, RADIUS_SM])
    .fill(if run_hovered {
        ghost_hover_fill()
    } else {
        Color::TRANSPARENT
    })
    .gap(4.0)
    .padding(Edges::xy(5.0, 0.0))
    .align(Align::Center)
    .child(El::icon(
        icons::svg(AppIcon::Play),
        ICON_SM,
        if run_hovered {
            t().accent_foreground
        } else {
            muted()
        },
    ))
    .child(
        El::text(
            label,
            FS_SMALL,
            if run_hovered {
                t().accent_foreground
            } else {
                muted()
            },
        )
        .size(Size::Fixed(88.0), Size::Fixed(16.0)),
    );
    run = match recent {
        Some((index, _)) => run.on_press(move |s: &mut State| s.run_quick_command(index)),
        // Nothing saved yet: the Run segment opens the menu, which offers "Manage".
        None => run.on_press(|s: &mut State| s.open_quick_menu()),
    };
    let chevron = crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &menu_key,
            &tr("shell.popovers.quick_commands"),
            icons::svg(AppIcon::ChevronDown),
        )
        .icon_size(11.0)
        .ink(if menu_hovered {
            t().accent_foreground
        } else {
            muted()
        })
        .fill(if menu_hovered {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::view::theme::RADIUS_NONE),
        |s: &mut State| s.open_quick_menu(),
    )
    .radius_corners([0.0, RADIUS_SM, RADIUS_SM, 0.0]);
    row()
        .size(Size::Fixed(uncounted_run_w() + 27.0), Size::Fixed(24.0))
        .radius(RADIUS_MD)
        .border(over(t().border, header_surface(state)), 1.0)
        .clip()
        .align(Align::Center)
        .child(run)
        .child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(14.0))
                .fill(over(t().border, header_surface(state))),
        )
        .child(chevron)
}

/// Width of the quick-command Run segment (icon, 56px label, padding and gap folded in).
const fn uncounted_run_w() -> f32 {
    115.0
}

// ---- status bar popovers ---------------------------------------------------------------------

#[allow(
    clippy::too_many_arguments,
    reason = "view builder: each argument is one independent layout input"
)]
fn status_popover(
    key: &str,
    title: &str,
    detail: &str,
    panel_w: f32,
    body_h: f32,
    width: f32,
    height: f32,
    children: Vec<El>,
) -> El {
    let pad = PAD + 1.0;
    let panel_h = 2.0 * pad + 30.0 + body_h;
    let mut menu = menu_surface(key)
        .role("dialog")
        .label(title.to_owned())
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(30.0))
                .padding(Edges::xy(8.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .child(fixed_label_semibold(title, FS_SMALL, muted(), 16.0))
                .child(spacer())
                .child(fixed_label(detail, FS_TINY, dim(), 16.0)),
        );
    for child in children {
        menu = menu.child(child);
    }
    let panel_w = panel_w.min(width - 16.0);
    let left = (width - panel_w - 14.0).max(8.0).round();
    let top = (height - STATUS_H - panel_h - 8.0).max(8.0).round();
    dialog_menu_frame(
        &format!("{key}.scrim"),
        menu,
        (left, top, panel_w, panel_h),
        (width, height),
    )
}

fn status_text_row(key: String, label: &str, detail: &str, width: f32, selected: bool) -> El {
    let mut el = row()
        .key(key)
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .fill(if selected {
            fg_u8(ALPHA_TINT)
        } else {
            Color::TRANSPARENT
        });
    el = el.child(fixed_label(label, FS_BODY, fg_text(), 18.0));
    if !detail.is_empty() {
        el = el.child(fixed_label(detail, FS_TINY, muted(), 16.0));
    }
    el
}

fn caffeinate_panel(state: &State, width: f32, height: f32) -> El {
    use crate::keepawake::KeepAwakeMode;
    const PANEL_W: f32 = 264.0;
    let mode = state.status_keepawake_mode();
    let active = state.status_keepawake_active();
    let status = format!(
        "{} · {}",
        match mode {
            KeepAwakeMode::Always => tr("shell.status.keepawake_always"),
            KeepAwakeMode::Busy => tr("shell.status.keepawake_busy"),
            KeepAwakeMode::Off => tr("shell.status.keepawake_off"),
        },
        if active {
            tr("shell.status.keepawake_always")
        } else {
            tr("shell.status.keepawake_off")
        }
    );
    let inner = PANEL_W - 2.0 * (PAD + 1.0);
    let modes: [(KeepAwakeMode, &str, &str); 3] = [
        (
            KeepAwakeMode::Always,
            "caffeinate.on",
            "shell.status.keepawake_always_desc",
        ),
        (
            KeepAwakeMode::Busy,
            "caffeinate.auto",
            "shell.status.keepawake_busy_desc",
        ),
        (
            KeepAwakeMode::Off,
            "caffeinate.off",
            "shell.status.keepawake_off_desc",
        ),
    ];
    let mut children = Vec::new();
    for (value, key, desc_key) in modes {
        let label = match value {
            KeepAwakeMode::Always => tr("shell.status.keepawake_always"),
            KeepAwakeMode::Busy => tr("shell.status.keepawake_busy"),
            KeepAwakeMode::Off => tr("shell.status.keepawake_off"),
        };
        let desc = fit_text(&tr(desc_key), FS_TINY, inner - 16.0 - 14.0 - 8.0, false);
        let selected = mode == value;
        children.push(
            row()
                .key(key)
                .role("menuitemradio")
                .label(tr_args(
                    "shell.popovers.label_desc",
                    &[("label", Arg::Str(&label)), ("desc", Arg::Str(&desc))],
                ))
                .checked(selected)
                .focusable(true)
                .size(Size::Fixed(inner), Size::Fixed(46.0))
                .radius(RADIUS_MD)
                .padding(Edges::xy(8.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .fill(if selected {
                    fg_u8(ALPHA_TINT)
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| s.status_set_keepawake_mode(value))
                .child(if selected {
                    El::icon(icons::svg(AppIcon::Check), ICON_MD, fg_text())
                } else {
                    row().size(Size::Fixed(14.0), Size::Fixed(14.0))
                })
                .child(
                    col()
                        .size(Size::Grow(1.0), Size::Fixed(34.0))
                        .gap(0.0)
                        .justify(Justify::Center)
                        .child(fixed_label_medium(&label, FS_BODY, fg_text(), 18.0))
                        .child(fixed_label(&desc, FS_TINY, muted(), 16.0)),
                ),
        );
    }
    status_popover(
        "caffeinate.panel",
        &tr("shell.status.caffeinate_title"),
        &status,
        PANEL_W,
        3.0 * 46.0,
        width,
        height,
        children,
    )
}

fn accounts_panel(state: &State, width: f32, height: f32) -> El {
    const PANEL_W: f32 = 296.0;
    let rows = state.accounts_view();
    let inner = PANEL_W - 2.0 * (PAD + 1.0);
    let mut children = Vec::new();
    if rows.is_empty() {
        children.push(status_text_row(
            "accounts.empty".to_owned(),
            &tr("shell.popovers.no_ports"),
            "",
            inner,
            false,
        ));
    }
    for account in rows {
        let id = account.id.clone();
        let detail = fit_text(
            &format!("{} · {}", account.base_host, account.default_model),
            FS_TINY,
            (inner - 16.0 - 14.0 - 8.0).max(40.0),
            false,
        );
        let el = row()
            .key(format!("accounts.row.{}", account.id))
            .role("menuitemradio")
            .label(tr_args(
                "shell.popovers.name_detail",
                &[
                    ("name", Arg::Str(&account.name)),
                    ("detail", Arg::Str(&detail)),
                ],
            ))
            .checked(account.active)
            .focusable(true)
            .size(Size::Fixed(inner), Size::Fixed(40.0))
            .radius(RADIUS_MD)
            .padding(Edges::xy(8.0, 0.0))
            .gap(8.0)
            .align(Align::Center)
            .fill(if account.active {
                fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| {
                s.accounts_select(&id);
                s.close_nav_overlay();
            })
            .child(if account.active {
                El::icon(icons::svg(AppIcon::Check), ICON_MD, fg_text())
            } else {
                row().size(Size::Fixed(14.0), Size::Fixed(14.0))
            })
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(30.0))
                    .gap(0.0)
                    .justify(Justify::Center)
                    .child(fixed_label_medium(&account.name, FS_BODY, fg_text(), 17.0))
                    .child(fixed_label(&detail, FS_TINY, muted(), 14.0)),
            );
        children.push(el);
    }
    status_popover(
        "accounts.panel",
        &tr("shell.status.accounts_title"),
        &state.account_active_name(),
        PANEL_W,
        children.len() as f32 * 44.0,
        width,
        height,
        children,
    )
}

fn attention_panel(state: &State, width: f32, height: f32) -> El {
    const PANEL_W: f32 = 360.0;
    let items = state.attention_items();
    let count = items.len();
    let inner = PANEL_W - 2.0 * (PAD + 1.0);
    let mut children = Vec::new();
    if items.is_empty() {
        children.push(status_text_row(
            "attention.empty".to_owned(),
            &tr("shell.status.no_attention"),
            "",
            inner,
            false,
        ));
    }
    for item in items {
        let key = item.key.clone();
        let item_key = key.clone();
        let budget = (inner - 16.0 - 14.0 - 8.0).max(40.0);
        let title = fit_text(&item.title, FS_BODY, budget, true);
        let detail = fit_text(&item.detail, FS_TINY, budget, false);
        let el = row()
            .key(key)
            .role("menuitem")
            .label(format!("{} · {}", item.title, item.detail))
            .focusable(true)
            .size(Size::Fixed(inner), Size::Fixed(44.0))
            .radius(RADIUS_MD)
            .padding(Edges::xy(8.0, 0.0))
            .gap(8.0)
            .align(Align::Center)
            .on_press(move |s: &mut State| s.attention_activate(&item_key))
            .child(El::icon(icons::svg(AppIcon::CircleAlert), ICON_MD, muted()))
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(34.0))
                    .gap(0.0)
                    .justify(Justify::Center)
                    .child(fixed_label_medium(&title, FS_BODY, fg_text(), 18.0))
                    .child(fixed_label(&detail, FS_TINY, muted(), 16.0)),
            );
        children.push(el);
    }
    status_popover(
        "attention.panel",
        &tr("shell.status.attention_title"),
        &count.to_string(),
        PANEL_W,
        (children.len() as f32 * 44.0).max(40.0),
        width,
        height,
        children,
    )
}

fn resources_panel(state: &State, width: f32, height: f32) -> El {
    const PANEL_W: f32 = 320.0;
    let snap = state.status_resources();
    let inner = PANEL_W - 2.0 * (PAD + 1.0);
    let memory = format!("{:.1} MB", snap.rss_kib as f64 / 1024.0);
    let rows: [(&str, &str, String); 5] = [
        ("resources.memory", "shell.status.memory", memory),
        (
            "resources.sessions",
            "shell.status.sessions_count",
            snap.sessions.to_string(),
        ),
        (
            "resources.agents",
            "shell.status.agents_count",
            snap.agents.to_string(),
        ),
        (
            "resources.terminals",
            "shell.status.terminals_count",
            snap.terminals.to_string(),
        ),
        (
            "resources.tokens",
            "shell.status.tokens_total",
            format_tokens(snap.tokens),
        ),
    ];
    let mut children = Vec::new();
    for (id, label_key, value) in rows {
        let label = tr(label_key);
        let value_w = text_width_px(&value, FS_TINY, true) + 1.0;
        children.push(
            row()
                .key(id.to_string())
                .size(Size::Fixed(inner), Size::Fixed(ROW_H))
                .radius(RADIUS_MD)
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(&label, FS_BODY, muted(), 18.0))
                .child(spacer())
                .child(
                    El::text(value, FS_TINY, fg_text())
                        .size(Size::Fixed(value_w), Size::Fixed(16.0)),
                ),
        );
    }
    let usage = state.status_resource_usage();
    let mb = |kib: u64| format!("{:.1} MB", kib as f64 / 1024.0);
    for terminal in &usage.terminals {
        let detail = tr_args(
            "sidebar_home.resources.usage",
            &[
                ("size", Arg::Str(&mb(terminal.rss_kib))),
                ("n", Arg::Usize(terminal.processes)),
            ],
        );
        let pid = terminal.pid;
        let stop = tr("sidebar_home.resources.stop");
        let stop_w = text_width_px(&stop, FS_TINY, true) + 12.0;
        let key = format!("resources.stop.{pid}");
        children.push(
            status_text_row(
                format!("resources.shell.{pid}"),
                &terminal.title,
                &detail,
                inner - stop_w - 8.0,
                false,
            )
            .size(Size::Fixed(inner), Size::Fixed(ROW_H))
            .child(
                El::text(stop.clone(), FS_TINY, red())
                    .key(key)
                    .role("button")
                    .label(stop)
                    .focusable(true)
                    .on_press(move |s: &mut State| s.stop_terminal_process(pid))
                    .size(Size::Fixed(stop_w), Size::Fixed(16.0)),
            ),
        );
    }
    for (name, kib) in usage.disk.iter().take(5) {
        children.push(status_text_row(
            format!("resources.disk.{name}"),
            name,
            &mb(*kib),
            inner,
            false,
        ));
    }
    status_popover(
        "resources.panel",
        &tr("shell.status.resources_title"),
        "",
        PANEL_W,
        children.len() as f32 * ROW_H,
        width,
        height,
        children,
    )
}

fn ssh_panel(state: &State, width: f32, height: f32) -> El {
    const PANEL_W: f32 = 300.0;
    if let Some(form) = state.ssh_add_form() {
        return super::super::terminal_browser_parts::ssh_dialog::overlay(
            state, form, width, height,
        );
    }
    let hosts = state.remote_hosts();
    let inner = PANEL_W - 2.0 * (PAD + 1.0);
    let mut children = Vec::new();
    if hosts.is_empty() {
        children.push(status_text_row(
            "ssh.empty".to_owned(),
            &tr("shell.status.ssh_none"),
            "",
            inner,
            false,
        ));
    }
    for (index, host) in hosts.iter().enumerate() {
        let status = state
            .remote_session(index)
            .map(|session| crate::view::settings::i18n::tr(session.status.label()))
            .unwrap_or_else(|| tr("shell.popovers.disconnected"));
        let budget = (inner - 16.0 - 14.0 - 8.0).max(40.0);
        let detail = fit_text(
            &tr_args(
                "shell.popovers.ssh_detail",
                &[
                    ("target", Arg::Str(&host.ssh_command())),
                    ("status", Arg::Str(&status)),
                ],
            ),
            FS_TINY,
            budget,
            false,
        );
        let label = fit_text(&host.label, FS_BODY, budget, true);
        let connected = state
            .remote_session(index)
            .is_some_and(|session| session.connected());
        let disconnect = tr("terminal_browser.ssh.disconnect");
        let disconnect_w = if connected {
            text_width_px(&disconnect, FS_TINY, true).ceil() + 16.0
        } else {
            0.0
        };
        let budget = (budget - disconnect_w).max(40.0);
        let detail = fit_text(&detail, FS_TINY, budget, false);
        let label = fit_text(&label, FS_BODY, budget, true);
        let mut line = row()
            .size(Size::Fixed(inner), Size::Fixed(44.0))
            .radius(RADIUS_MD)
            .align(Align::Center)
            .gap(4.0)
            .child(
                row()
                    .key(format!("ssh.host.{index}"))
                    .role("menuitem")
                    .label(tr_args(
                        "shell.popovers.name_detail",
                        &[
                            ("name", Arg::Str(&host.label)),
                            ("detail", Arg::Str(&detail)),
                        ],
                    ))
                    .focusable(true)
                    .size(Size::Grow(1.0), Size::Fixed(44.0))
                    .radius(RADIUS_MD)
                    .padding(Edges::xy(8.0, 0.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .on_press(move |s: &mut State| {
                        s.settings_remote_connect(index);
                        s.close_nav_overlay();
                    })
                    .child(El::icon(icons::svg(AppIcon::Server), ICON_MD, muted()))
                    .child(
                        col()
                            .size(Size::Grow(1.0), Size::Fixed(34.0))
                            .gap(0.0)
                            .justify(Justify::Center)
                            .child(fixed_label_medium(&label, FS_BODY, fg_text(), 18.0))
                            .child(fixed_label(&detail, FS_TINY, muted(), 16.0)),
                    ),
            );
        if connected {
            let key = format!("ssh.disconnect.{index}");
            line = line.child(
                row()
                    .key(key.clone())
                    .role("button")
                    .label(disconnect.clone())
                    .focusable(true)
                    .size(Size::Fixed(disconnect_w), Size::Fixed(24.0))
                    .radius(RADIUS_SM)
                    .center()
                    .fill(if is_hovered(state, &key) {
                        fg_u8(ALPHA_TINT)
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(move |s: &mut State| s.settings_remote_disconnect(index))
                    .child(fixed_label_medium(&disconnect, FS_TINY, muted(), 16.0)),
            );
        }
        children.push(line);
    }
    let add_label = tr("terminal_browser.ssh.add_row");
    children.push(
        row()
            .key("ssh.add.open")
            .role("button")
            .label(add_label.clone())
            .focusable(true)
            .size(Size::Fixed(inner), Size::Fixed(30.0))
            .radius(RADIUS_MD)
            .padding(Edges::xy(8.0, 0.0))
            .gap(8.0)
            .align(Align::Center)
            .fill(if is_hovered(state, "ssh.add.open") {
                fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .on_press(|s: &mut State| s.ssh_add_open())
            .child(El::icon(icons::svg(AppIcon::Plus), ICON_MD, muted()))
            .child(fixed_label_medium(&add_label, FS_SMALL, muted(), 16.0)),
    );
    let body_h = (hosts.len().max(1) as f32) * 44.0 + 30.0;
    status_popover(
        "ssh.panel",
        &tr("shell.status.ssh_title"),
        "",
        PANEL_W,
        body_h,
        width,
        height,
        children,
    )
}
