//! App header: sidebar toggle, tab strip and the right-hand chips.

use crate::icons::{self, AppIcon};
use crate::state::CenterTab;
use crate::state::i18n::Arg;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::metrics::{
    HEADER_CHIP_GAP_PX, HEADER_CHIP_H_PX, HEADER_CHIP_HOVER_ALPHA, HEADER_CHIP_ICON_PX,
    HEADER_COMPACT_BELOW_PX, HEADER_CONTROLS_INSET_PX, HEADER_GAP_PX,
    HEADER_INSPECTOR_TOGGLE_BELOW_PX, HEADER_PAD_LEFT_PX, HEADER_TRAFFIC_INSET_PX,
    INBOX_CHIP_CHROME_PX, INBOX_CHIP_MIN_W_PX, INSPECTOR_CHIP_CHROME_PX, INSPECTOR_CHIP_MIN_W_PX,
    SIDEBAR_TOGGLE_H_PX, SIDEBAR_TOGGLE_ICON_PX, SIDEBAR_TOGGLE_W_PX,
};
use crate::view::shell::session_tabs::session_tabs;
use crate::view::text::{format_tokens, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_SMALL, LINE_H_SMALL, RADIUS_SM, RADIUS_XS, edges, fg_text, header_surface,
    muted,
};
use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered};

pub(in crate::view) fn app_header(state: &State, main_w: f32, origin_x: f32) -> El {
    let compact = main_w < HEADER_COMPACT_BELOW_PX;
    let inspector_visible = state.layout_widths().inspector > 0.0;
    // The toggle stays while the panel is closed (it only needs room to open): defect 24.
    let show_inspector_toggle =
        inspector_visible || state.panels().viewport.0 >= HEADER_INSPECTOR_TOGGLE_BELOW_PX;
    let controls_inset = if cfg!(not(target_os = "macos")) && !inspector_visible {
        HEADER_CONTROLS_INSET_PX
    } else {
        0.0
    };
    let tokens_text = format_tokens(state.total_tokens());
    let cost = format!("${:.2}", state.total_cost());
    let cost_text = format!("{tokens_text} · {cost}");
    let unread = state.unread_count();
    let inbox_label = if unread > 0 {
        tr_args("shell.header.inbox_n", &[("n", Arg::Usize(unread))])
    } else {
        tr("shell.header.inbox")
    };
    let inbox_w = (text_width_px(&inbox_label, FS_SMALL, false) + INBOX_CHIP_CHROME_PX)
        .max(INBOX_CHIP_MIN_W_PX)
        .ceil();
    let inspector_w = if show_inspector_toggle {
        (text_width_px(&tr("shell.header.inspector"), FS_SMALL, false) + INSPECTOR_CHIP_CHROME_PX)
            .max(INSPECTOR_CHIP_MIN_W_PX)
            .ceil()
    } else {
        0.0
    };
    let pad_left = if cfg!(target_os = "macos") && !state.panels().sidebar_open {
        HEADER_TRAFFIC_INSET_PX
    } else {
        HEADER_PAD_LEFT_PX
    };
    let right_pad = if controls_inset > 0.0 {
        HEADER_CONTROLS_INSET_PX
    } else {
        HEADER_PAD_LEFT_PX
    };
    let show_sidebar_toggle = !state.panels().sidebar_open;
    let cost_w = if compact {
        0.0
    } else {
        (text_width_px(&cost_text, FS_SMALL, false) + 1.0).ceil()
    };
    let app_name = state.pane_prefs().show_titlebar_app_name.then_some("Lumen"); // i18n-ignore
    let name_w = app_name.map_or(0.0, |name| {
        (text_width_px(name, FS_SMALL, true) + 1.0).ceil()
    });
    let fixed_children = 1
        + usize::from(app_name.is_some())
        + usize::from(show_sidebar_toggle)
        + usize::from(!compact)
        + 1
        + usize::from(show_inspector_toggle);
    let gaps_w = fixed_children.saturating_sub(1) as f32 * HEADER_GAP_PX;
    let tabs_w = (main_w
        - pad_left
        - right_pad
        - gaps_w
        - if show_sidebar_toggle {
            SIDEBAR_TOGGLE_W_PX
        } else {
            0.0
        }
        - cost_w
        - name_w
        - inbox_w
        - inspector_w)
        .max(60.0);
    let mut bar = row()
        .size(
            Size::Grow(1.0),
            Size::Fixed(crate::theme_tokens::APP_HEADER_H - 1.0),
        )
        .fill(header_surface(state))
        .radius_corners([
            crate::theme_tokens::SHELL_CARD_RADIUS,
            if inspector_visible {
                0.0
            } else {
                crate::theme_tokens::SHELL_CARD_RADIUS
            },
            0.0,
            0.0,
        ])
        .padding(edges(pad_left, 0.0, right_pad, 0.0))
        .gap(HEADER_GAP_PX)
        .align(Align::Center);
    if !state.panels().sidebar_open {
        bar = bar.child(sidebar_toggle(state));
    }
    if let Some(name) = app_name {
        bar = bar.child(
            fixed_label_medium(name, FS_SMALL, fg_text(), LINE_H_SMALL)
                .size(Size::Fixed(name_w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    let tabs_origin = origin_x
        + pad_left
        + if show_sidebar_toggle {
            SIDEBAR_TOGGLE_W_PX + HEADER_GAP_PX
        } else {
            0.0
        }
        + if app_name.is_some() {
            name_w + HEADER_GAP_PX
        } else {
            0.0
        };
    bar = bar.child(session_tabs(
        state,
        tabs_w,
        header_surface(state),
        tabs_origin,
    ));
    if !compact {
        bar = bar.child(fixed_label(&cost_text, FS_SMALL, muted(), LINE_H_SMALL));
    }
    let inbox_active = state.panels().center_tab == CenterTab::Inbox;
    let panel_active = inspector_visible && state.panels().inspector_open;
    bar = bar.child(
        header_chip(
            state,
            HeaderChip {
                key: "inbox.toggle",
                aria: if unread > 0 {
                    tr_args("shell.rail.inbox_unread", &[("n", Arg::Usize(unread))])
                } else {
                    tr("shell.header.inbox")
                },
                label: &inbox_label,
                icon: AppIcon::Inbox,
                width: inbox_w,
                active: inbox_active,
                strong: unread > 0 || inbox_active,
            },
        )
        .on_press(|s: &mut State| s.toggle_inbox()),
    );
    if show_inspector_toggle {
        bar = bar.child(
            header_chip(
                state,
                HeaderChip {
                    key: "inspector.header.toggle",
                    aria: tr("shell.header.toggle_inspector"),
                    label: &tr("shell.header.inspector"),
                    icon: AppIcon::PanelRight,
                    width: inspector_w,
                    active: panel_active,
                    strong: panel_active,
                },
            )
            .on_press(|s: &mut State| s.toggle_inspector()),
        );
    }
    bar
}

/// The 30px sidebar toggle shown while the sidebar is collapsed.
fn sidebar_toggle(state: &State) -> El {
    row()
        .key("sidebar.toggle")
        .focusable(true)
        .size(
            Size::Fixed(SIDEBAR_TOGGLE_W_PX),
            Size::Fixed(SIDEBAR_TOGGLE_H_PX),
        )
        .radius(RADIUS_XS)
        .fill(if is_hovered(state, "sidebar.toggle") {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .center()
        .role("button")
        .label(tr("shell.rail.toggle_sidebar"))
        .on_press(|s: &mut State| s.toggle_sidebar())
        .child(El::icon(
            icons::svg(AppIcon::SidebarToggle),
            SIDEBAR_TOGGLE_ICON_PX,
            if is_hovered(state, "sidebar.toggle") {
                fg_text()
            } else {
                muted()
            },
        ))
}

/// A labelled header toggle (Inbox, Inspector): icon + medium label in a 24px pill.
struct HeaderChip<'a> {
    key: &'static str,
    aria: String,
    label: &'a str,
    icon: AppIcon,
    width: f32,
    active: bool,
    /// Foreground at full strength instead of muted.
    strong: bool,
}

fn header_chip(state: &State, chip: HeaderChip<'_>) -> El {
    let foreground = if chip.strong { fg_text() } else { muted() };
    row()
        .button(chip.key, chip.aria)
        .checked(chip.active)
        .size(Size::Fixed(chip.width), Size::Fixed(HEADER_CHIP_H_PX))
        .radius(RADIUS_SM)
        .fill(if chip.active {
            fg_u8(ALPHA_HOVER)
        } else if is_hovered(state, chip.key) {
            fg_u8(HEADER_CHIP_HOVER_ALPHA)
        } else {
            Color::TRANSPARENT
        })
        .center()
        .gap(HEADER_CHIP_GAP_PX)
        .child(El::icon(
            icons::svg(chip.icon),
            HEADER_CHIP_ICON_PX,
            foreground,
        ))
        .child(El::text(chip.label, FS_SMALL, foreground).medium().size(
            Size::Fixed(text_width_px(chip.label, FS_SMALL, false) + 1.0),
            Size::Fixed(LINE_H_SMALL),
        ))
}
