//! The SSH status popover.

use super::*;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::theme::{
    ALPHA_TINT, CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_SMALL, ICON_MD,
    LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, ROW_DETAIL_H, TEXT_PAIR_H, fg_text, muted,
};
use crate::view::widgets::inline_empty;

pub(super) fn ssh_panel(state: &State, width: f32, height: f32) -> El {
    const PANEL_W: f32 = 300.0;
    if let Some(form) = state.ssh_add_form() {
        return crate::view::shell::ssh_dialog::overlay(state, form, width, height);
    }
    let hosts = state.remote_hosts();
    let inner = PANEL_W - 2.0 * PAD;
    let mut children = Vec::new();
    if hosts.is_empty() {
        children.push(
            row()
                .key("ssh.empty")
                .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
                .child(inline_empty(&tr("shell.status.ssh_none"), "", inner)),
        );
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
            FS_CAPTION,
            budget,
            false,
        );
        let label = fit_text(&host.label, FS_BODY, budget, true);
        let connected = state
            .remote_session(index)
            .is_some_and(|session| session.connected());
        let disconnect = tr("terminal_browser.ssh.disconnect");
        let disconnect_w = if connected {
            text_width_px(&disconnect, FS_CAPTION, true).ceil() + 16.0
        } else {
            0.0
        };
        let budget = (budget - disconnect_w).max(40.0);
        let detail = fit_text(&detail, FS_CAPTION, budget, false);
        let label = fit_text(&label, FS_BODY, budget, true);
        let mut line = row()
            .size(Size::Fixed(inner), Size::Fixed(ROW_DETAIL_H))
            .radius(RADIUS_MD)
            .align(Align::Center)
            .gap(SPACE_XS)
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
                    .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
                    .radius(RADIUS_MD)
                    .padding(Edges::xy(SPACE_MD, 0.0))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .on_press(move |s: &mut State| {
                        s.settings_remote_connect(index);
                        s.close_nav_overlay();
                    })
                    .child(El::icon(icons::svg(AppIcon::Server), ICON_MD, muted()))
                    .child(
                        col()
                            .size(Size::Grow(1.0), Size::Fixed(TEXT_PAIR_H))
                            .gap(0.0)
                            .justify(Justify::Center)
                            .child(fixed_label_medium(&label, FS_BODY, fg_text(), LINE_H_BODY))
                            .child(fixed_label(&detail, FS_CAPTION, muted(), LINE_H_SMALL)),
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
                    .size(Size::Fixed(disconnect_w), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_SM)
                    .center()
                    .fill(if is_hovered(state, &key) {
                        fg_u8(ALPHA_TINT)
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(move |s: &mut State| s.settings_remote_disconnect(index))
                    .child(fixed_label_medium(
                        &disconnect,
                        FS_CAPTION,
                        muted(),
                        LINE_H_SMALL,
                    )),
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
            .size(Size::Fixed(inner), Size::Fixed(CONTROL))
            .radius(RADIUS_MD)
            .padding(Edges::xy(SPACE_MD, 0.0))
            .gap(SPACE_MD)
            .align(Align::Center)
            .fill(if is_hovered(state, "ssh.add.open") {
                fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .on_press(|s: &mut State| s.ssh_add_open())
            .child(El::icon(icons::svg(AppIcon::Plus), ICON_MD, muted()))
            .child(fixed_label_medium(
                &add_label,
                FS_SMALL,
                muted(),
                LINE_H_SMALL,
            )),
    );
    let body_h = (hosts.len().max(1) as f32) * ROW_DETAIL_H + CONTROL;
    status_popover(
        state,
        None,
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
