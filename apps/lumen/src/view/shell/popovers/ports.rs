//! The listening ports popover.

use super::*;
use crate::theme_tokens::{SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM};

// ---- ports -----------------------------------------------------------------------------------

/// The Ports modal is 340px wide, like the forward form it opens.
pub(super) const PORTS_W: f32 = crate::view::shell::ports::W;

pub(super) const PORTS_ROWS_MAX: usize = 8;

/// Three-line row: `:port` + process, address, owning workspace.
pub(super) const PORT_ROW_H: f32 = 52.0;

/// Two-line row of a forward.
pub(super) const FORWARD_ROW_H: f32 = 40.0;

pub(super) const PORT_SECTION_H: f32 = 22.0;

pub(super) const PORTS_EMPTY_H: f32 = 96.0;

pub(super) const PORTS_HEADER_H: f32 = 30.0;

/// Gap above and height of the footer button.
pub(super) const PORTS_FOOT_H: f32 = 8.0 + 28.0;

/// A 24px icon button revealed with its row.
pub(super) fn port_action(
    key: String,
    label: String,
    svg: &'static str,
    reveal: bool,
    hot: Color,
) -> El {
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
pub(super) fn ports_panel(state: &State, width: f32, height: f32) -> El {
    if let Some(dialog) = state.ports_dialog() {
        return crate::view::shell::ports::overlay(state, dialog, width, height);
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
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_MD)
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
                .gap(SPACE_MD)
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
            .padding(Edges::xy(SPACE_MD, 0.0))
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
                .padding(Edges::xy(SPACE_2XS, 0.0))
                .gap(SPACE_2XS)
                .align(Align::Center)
                .fill(if reveal {
                    fg_u8(ALPHA_TINT)
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(FORWARD_ROW_H - 4.0))
                        .padding(Edges::xy(SPACE_SM, 0.0))
                        .gap(SPACE_LG)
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
                    .gap(SPACE_MD)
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
                .padding(Edges::xy(SPACE_2XS, 0.0))
                .gap(SPACE_2XS)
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
                        .padding(Edges::xy(SPACE_SM, 0.0))
                        .gap(SPACE_LG)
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
            .padding(edges(0.0, SPACE_MD, 0.0, 0.0))
            .align(Align::Center)
            .child(
                row()
                    .key("ports.forward")
                    .role("button")
                    .label(forward_label.clone())
                    .focusable(true)
                    .size(Size::Grow(1.0), Size::Fixed(28.0))
                    .radius(RADIUS_MD)
                    .gap(SPACE_SM)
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
        .shadow(crate::view::theme::Elevation::Dialog.shadow())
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
pub(super) const REMOTE_PORT_ROWS: usize = 6;

pub(super) const REMOTE_PORT_ROW_H: f32 = 28.0;

/// A section per connected host with its listening ports, each with one-click forwarding, and
/// the height they take.
pub(super) fn remote_port_rows(state: &State, inner: f32) -> (Vec<El>, f32) {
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
                .padding(Edges::xy(SPACE_MD, 0.0))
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
                    .padding(edges(SPACE_MD, 0.0, SPACE_2XS, 0.0))
                    .gap(SPACE_LG)
                    .align(Align::Center)
                    .child(El::icon(icons::svg(AppIcon::Server), ICON_MD, muted()))
                    .child(
                        row()
                            .size(Size::Grow(1.0), Size::Fixed(16.0))
                            .gap(SPACE_MD)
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
                    .padding(Edges::xy(SPACE_MD, 0.0))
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
