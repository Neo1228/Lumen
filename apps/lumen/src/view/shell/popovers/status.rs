//! The status bar popovers.

use super::*;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::theme::{
    ALPHA_TINT, CONTROL, CONTROL_COMPACT, FS_BODY, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM,
    LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, ROW_DETAIL_H, TEXT_PAIR_H, dim, fg_text,
    header_surface, muted, over,
};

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
    let mut run =
        crate::view::widgets::press::Pressable::new(run_key, tr("shell.popovers.quick_run_aria"))
            .frame(row())
            .size(Size::Fixed(uncounted_run_w()), Size::Fixed(CONTROL_COMPACT))
            .radius_corners([RADIUS_SM, 0.0, 0.0, RADIUS_SM])
            .fill(if run_hovered {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .gap(SPACE_XS)
            .padding(Edges::xy(SPACE_XS, 0.0))
            .align(Align::Center)
            .child(El::icon(
                icons::svg(AppIcon::Play),
                ICON_SM,
                if run_hovered { t().text } else { muted() },
            ))
            .child(
                El::text(
                    label,
                    FS_SMALL,
                    if run_hovered { t().text } else { muted() },
                )
                .size(Size::Fixed(88.0), Size::Fixed(LINE_H_SMALL)),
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
        .icon_size(ICON_MD)
        .ink(if menu_hovered { t().text } else { muted() })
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
        .size(
            Size::Fixed(uncounted_run_w() + 27.0),
            Size::Fixed(CONTROL_COMPACT),
        )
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
pub(super) const fn uncounted_run_w() -> f32 {
    115.0
}

// ---- status bar popovers ---------------------------------------------------------------------

#[allow(
    clippy::too_many_arguments,
    reason = "view builder: each argument is one independent layout input"
)]
pub(super) fn status_popover(
    state: &State,
    left_edge: Option<f32>,
    key: &str,
    title: &str,
    detail: &str,
    panel_w: f32,
    body_h: f32,
    width: f32,
    height: f32,
    children: Vec<El>,
) -> El {
    let pad = PAD;
    let panel_h = 2.0 * pad + CONTROL + body_h;
    let mut menu = menu_surface(key)
        .role("dialog")
        .label(title.to_owned())
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL))
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(fixed_label_semibold(title, FS_SMALL, muted(), LINE_H_SMALL))
                .child(spacer())
                .child(fixed_label(detail, FS_CAPTION, dim(), LINE_H_SMALL)),
        );
    for child in children {
        menu = menu.child(child);
    }
    let panel_w = panel_w.min(width - 16.0);
    let Fitted {
        panel: menu,
        panel_h,
        ..
    } = fit_panel(
        state,
        key,
        menu,
        panel_w,
        panel_h,
        popover_room(height),
        (1, 0),
    );
    // At the right end of the status bar unless the control that opens it is elsewhere.
    let left = left_edge.unwrap_or(width - panel_w - 14.0).max(8.0).round();
    let top = (height - STATUS_H - panel_h - 8.0).max(8.0).round();
    dialog_menu_frame(
        &format!("{key}.scrim"),
        menu,
        (left, top, panel_w, panel_h),
        (width, height),
    )
}

pub(super) fn status_text_row(
    key: String,
    label: &str,
    detail: &str,
    width: f32,
    selected: bool,
) -> El {
    let mut el = row()
        .key(key)
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .fill(if selected {
            fg_u8(ALPHA_TINT)
        } else {
            Color::TRANSPARENT
        });
    el = el.child(fixed_label(label, FS_BODY, fg_text(), LINE_H_BODY));
    if !detail.is_empty() {
        el = el.child(fixed_label(detail, FS_CAPTION, muted(), LINE_H_SMALL));
    }
    el
}

pub(super) fn caffeinate_panel(state: &State, width: f32, height: f32) -> El {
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
    let inner = PANEL_W - 2.0 * PAD;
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
        let desc = fit_text(&tr(desc_key), FS_CAPTION, inner - 16.0 - 14.0 - 8.0, false);
        let selected = mode == value;
        children.push(
            row()
                .key(key)
                .role("menuitemradio")
                .control()
                .label(tr_args(
                    "shell.popovers.label_desc",
                    &[("label", Arg::Str(&label)), ("desc", Arg::Str(&desc))],
                ))
                .checked(selected)
                .focusable(true)
                .size(Size::Fixed(inner), Size::Fixed(ROW_DETAIL_H))
                .radius(RADIUS_MD)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_MD)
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
                        .size(Size::Grow(1.0), Size::Fixed(TEXT_PAIR_H))
                        .gap(0.0)
                        .justify(Justify::Center)
                        .child(fixed_label_medium(&label, FS_BODY, fg_text(), LINE_H_BODY))
                        .child(fixed_label(&desc, FS_CAPTION, muted(), LINE_H_SMALL)),
                ),
        );
    }
    status_popover(
        state,
        None,
        "caffeinate.panel",
        &tr("shell.status.caffeinate_title"),
        &status,
        PANEL_W,
        3.0 * ROW_DETAIL_H,
        width,
        height,
        children,
    )
}
