//! Popovers of the workspace features: the quick-commands menu and the ports panel, plus the
//! quick-commands button of the terminal header.

use crate::icons::{self, AppIcon};
use crate::state::NavOverlay;
use crate::state::i18n::Arg;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, MENU_SCRIM_ALPHA, RADIUS_MD, STATUS_H, dim, fg_text,
    muted,
};
use crate::view::widgets::{
    fixed_label, fixed_label_semibold, ghost_hover_fill, is_hovered, modal_overlay,
    popover_surface, scrim, spacer,
};

/// The open popover (quick menu or ports panel), if one is.
pub(in crate::view) fn nav_popover_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    match state.nav_overlay() {
        NavOverlay::QuickMenu => Some(quick_menu(state, width, height)),
        NavOverlay::Ports => Some(ports_panel(state, width, height)),
        _ => None,
    }
}

const MENU_W: f32 = 380.0;
const ROW_H: f32 = 30.0;
const PAD: f32 = 7.0;

fn menu_surface(key: &str) -> El {
    popover_surface(key).clip()
}

/// What a popover row shows.
struct MenuRow<'a> {
    key: String,
    label: &'a str,
    detail: &'a str,
    trailing: &'a str,
    svg: &'static str,
    highlighted: bool,
    inner: f32,
}

/// A 30px row of a popover: leading icon, label, detail, trailing text.
fn menu_row(row_spec: &MenuRow<'_>, press: impl Fn(&mut State) + 'static) -> El {
    let MenuRow {
        key,
        label,
        detail,
        trailing,
        svg,
        highlighted,
        inner,
    } = row_spec;
    let (label, detail, trailing, svg) = (*label, *detail, *trailing, *svg);
    let (highlighted, inner) = (*highlighted, *inner);
    let key = key.clone();
    let label_budget = if detail.is_empty() {
        inner * 0.8
    } else {
        inner * 0.4
    };
    let label_shown = fit_text(label, FS_BODY, label_budget, true);
    let detail_budget =
        inner - 14.0 - 10.0 - text_width_px(&label_shown, FS_BODY, true) - 10.0 - 40.0;
    let detail_shown = fit_text(detail, FS_CAPTION, detail_budget.max(20.0), false);
    row()
        .button(key, label.to_owned())
        .role("menuitem")
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .gap(10.0)
        .align(Align::Center)
        .fill(if highlighted {
            fg_u8(23)
        } else {
            Color::TRANSPARENT
        })
        .on_press(press)
        .child(El::icon(svg, 13.0, muted()))
        .child(fixed_label_semibold(&label_shown, FS_BODY, fg_text(), 18.0))
        .child(fixed_label(&detail_shown, FS_CAPTION, muted(), 16.0))
        .child(spacer())
        .child(fixed_label(trailing, FS_CAPTION, dim(), 16.0))
}

/// Command-menu style list of the saved quick commands, over the dim scrim like Quick Open.
fn quick_menu(state: &State, width: f32, height: f32) -> El {
    let panel_w = MENU_W.min(width - 32.0);
    let inner = panel_w - 2.0 * (PAD + 1.0);
    let commands = state.quick_commands();
    let cursor = state.quick_menu_cursor();
    let rows = commands.len() + 1;
    let panel_h = 2.0 * (PAD + 1.0) + ROW_H * rows as f32 + 2.0 + 30.0;
    let mut menu = menu_surface("quick.menu")
        .role("menu")
        .label(tr("shell.popovers.quick_commands"))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(30.0))
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &tr("shell.popovers.quick_commands"),
                    FS_SMALL,
                    muted(),
                    16.0,
                )),
        );
    for (index, saved) in commands.iter().enumerate() {
        menu = menu.child(menu_row(
            &MenuRow {
                key: format!("quick.menu.{index}"),
                label: &saved.label,
                detail: &saved.command.replace('\n', " ↵ "),
                trailing: if saved.enter { "↵" } else { "" },
                svg: nav_icons::ZAP,
                highlighted: cursor == index,
                inner,
            },
            move |s: &mut State| s.run_quick_command(index),
        ));
    }
    menu = menu.child(menu_row(
        &MenuRow {
            key: "quick.menu.manage".to_owned(),
            label: &tr("shell.popovers.manage_quick"),
            detail: "",
            trailing: "",
            svg: icons::svg(AppIcon::Settings),
            highlighted: cursor == commands.len(),
            inner,
        },
        |s: &mut State| s.open_quick_manage(),
    ));
    let left = ((width - panel_w) / 2.0).round();
    let top = (height * 0.2).round();
    dialog_menu_frame(
        "quick.menu.scrim",
        menu,
        (left, top, panel_w, panel_h),
        (width, height),
    )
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

const PORTS_W: f32 = 360.0;
const PORTS_ROWS_MAX: usize = 8;

/// The ports panel, anchored above the status bar's ports segment.
fn ports_panel(state: &State, width: f32, height: f32) -> El {
    let ports = state.ports_view();
    let panel_w = PORTS_W.min(width - 16.0);
    let inner = panel_w - 2.0 * (PAD + 1.0);
    let cursor = state.ports_cursor().min(ports.len().saturating_sub(1));
    let first = cursor.saturating_sub(PORTS_ROWS_MAX - 1);
    let shown: Vec<_> = ports
        .iter()
        .enumerate()
        .skip(first)
        .take(PORTS_ROWS_MAX)
        .collect();
    let body_rows = shown.len().max(1);
    let panel_h = 2.0 * (PAD + 1.0) + 30.0 + ROW_H * body_rows as f32 + 2.0;
    let mut menu = menu_surface("ports.panel")
        .role("dialog")
        .label(tr("shell.popovers.ports"))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(30.0))
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &tr("shell.popovers.ports"),
                    FS_SMALL,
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
                )),
        );
    if shown.is_empty() {
        menu = menu.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(
                    &tr("shell.popovers.no_ports"),
                    FS_BODY,
                    muted(),
                    18.0,
                )),
        );
    }
    for (index, port) in shown {
        let port_number = port.port;
        let label = format!(":{}", port.port);
        let detail = format!("{} · {}", port.process, port.workspace);
        menu = menu.child(menu_row(
            &MenuRow {
                key: format!("ports.open.{index}"),
                label: &label,
                detail: &detail,
                trailing: &tr("shell.popovers.open"),
                svg: nav_icons::EXTERNAL_LINK,
                highlighted: cursor == index,
                inner,
            },
            move |s: &mut State| s.open_port(port_number),
        ));
    }
    let left = (width - panel_w - 8.0).max(8.0).round();
    let top = (height - STATUS_H - panel_h - 6.0).max(8.0).round();
    dialog_menu_frame(
        "ports.scrim",
        menu,
        (left, top, panel_w, panel_h),
        (width, height),
    )
}

// ---- terminal header button --------------------------------------------------------------------

/// The terminal header's quick-commands button: opens the menu of saved commands.
pub(in crate::view) fn quick_commands_button(state: &State, key_prefix: &str) -> El {
    let key = format!("{key_prefix}terminal.quick");
    let hovered = is_hovered(state, &key);
    row()
        .button(key, tr("shell.popovers.quick_commands"))
        .size(Size::Fixed(25.0), Size::Fixed(24.0))
        .fill(if hovered {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .center()
        .on_press(|s: &mut State| s.open_quick_menu())
        .child(El::icon(
            nav_icons::ZAP,
            13.0,
            if hovered {
                t().accent_foreground
            } else {
                muted()
            },
        ))
}
