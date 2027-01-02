//! App header: sidebar toggle, tab strip and the right-hand chips.

use crate::icons::{self, AppIcon};
use crate::state::CenterTab;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::metrics::{
    HEADER_CHIP_GAP_PX, HEADER_CHIP_H_PX, HEADER_CHIP_HOVER_ALPHA, HEADER_CHIP_ICON_PX,
    HEADER_COMPACT_BELOW_PX, HEADER_CONTROLS_INSET_PX, HEADER_GAP_PX, HEADER_PAD_LEFT_PX,
    HEADER_TRAFFIC_INSET_PX, INBOX_CHIP_CHROME_PX, INBOX_CHIP_MIN_W_PX, SIDEBAR_TOGGLE_H_PX,
    SIDEBAR_TOGGLE_ICON_PX, SIDEBAR_TOGGLE_W_PX,
};
use crate::view::shell::session_tabs::session_tabs;
use crate::view::shell::status::{session_usage_text, status_shows_session};
use crate::view::text::text_width_px;
use crate::view::theme::{
    ALPHA_HOVER, FS_SMALL, LINE_H_SMALL, RADIUS_SM, RADIUS_XS, edges, fg_text, header_surface,
    muted,
};
use crate::view::widgets::{fixed_label, is_hovered};
use lumen_i18n::Arg;

pub(in crate::view) fn app_header(state: &State, main_w: f32, origin_x: f32) -> El {
    let compact = main_w < HEADER_COMPACT_BELOW_PX;
    let widths = state.layout_widths();
    let inspector_visible = widths.inspector > 0.0 && !widths.inspector_overlay;
    let controls_inset = if cfg!(not(target_os = "macos")) && !inspector_visible {
        HEADER_CONTROLS_INSET_PX
    } else {
        0.0
    };
    let cost_text = session_usage_text(state).filter(|_| !status_shows_session(state));
    let unread = state.unread_count();
    let inbox_label = if unread > 0 {
        tr_args("shell.header.inbox_n", &[("n", Arg::Usize(unread))])
    } else {
        tr("shell.header.inbox")
    };
    let inbox_w = (text_width_px(&inbox_label, FS_SMALL, false) + INBOX_CHIP_CHROME_PX)
        .max(INBOX_CHIP_MIN_W_PX)
        .ceil();
    // An open inspector carries its own close button in the same strip. Icon only: the tooltip
    // and accessible name say what it does.
    let inspector_toggle = !inspector_visible;
    let inspector_w = if inspector_toggle {
        HEADER_CHIP_H_PX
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
    // The rail already carries the inbox while the sidebar is open.
    let show_inbox = show_sidebar_toggle;
    let meter = cost_text.filter(|_| !compact);
    let cost_w = meter.as_ref().map_or(0.0, |text| {
        (text_width_px(text, FS_SMALL, false) + 1.0).ceil()
    });
    let fixed_children = 1
        + usize::from(show_sidebar_toggle)
        + usize::from(meter.is_some())
        + usize::from(show_inbox)
        + usize::from(inspector_toggle);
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
        - if show_inbox { inbox_w } else { 0.0 }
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
    let tabs_origin = origin_x
        + pad_left
        + if show_sidebar_toggle {
            SIDEBAR_TOGGLE_W_PX + HEADER_GAP_PX
        } else {
            0.0
        };
    bar = bar.child(session_tabs(
        state,
        tabs_w,
        header_surface(state),
        tabs_origin,
    ));
    if let Some(text) = &meter {
        bar = bar.child(fixed_label(text, FS_SMALL, muted(), LINE_H_SMALL));
    }
    let inbox_active = state.panels().center_tab == CenterTab::Inbox;
    let panel_active = state.inspector_shown() && state.panels().inspector_open;
    if show_inbox {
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
    }
    if inspector_toggle {
        bar = bar.child(
            header_chip(
                state,
                HeaderChip {
                    key: "inspector.header.toggle",
                    aria: tr("shell.header.toggle_inspector"),
                    label: "",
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

/// The sidebar toggle shown while the sidebar is collapsed.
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
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .center()
        .role("button")
        .control()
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
    crate::view::widgets::press::Pressable::new(chip.key, chip.aria)
        .frame(row())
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
        .then_if(!chip.label.is_empty(), |el| {
            el.child(El::text(chip.label, FS_SMALL, foreground).medium().size(
                Size::Fixed(text_width_px(chip.label, FS_SMALL, false) + 1.0),
                Size::Fixed(LINE_H_SMALL),
            ))
        })
}
