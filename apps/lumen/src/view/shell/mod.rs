//! Window chrome: rail, sidebar, header, tab strips, dock panes, status bar.

pub(super) mod agent_glyphs;
pub(super) mod agents;
pub(super) mod board;
mod bots;
pub(in crate::view) mod dialog_kit;
pub(super) mod dialogs;
pub(super) mod dialogs_add;
pub(super) mod dialogs_new;
pub(super) mod dialogs_setup;
pub(super) mod dialogs_task;
pub(super) mod dock;
pub(super) mod drawer;
pub(super) mod editor_pane;
pub(super) mod header;
pub(in crate::view) mod link_ask;
pub(super) mod metrics;
pub(super) mod nav_icons;
mod new_tab;
pub(super) mod panes;
pub(in crate::view) mod pet;
pub(super) mod popovers;
pub(in crate::view) mod ports;
pub(in crate::view) mod quick_menu;
pub(super) mod rail;
pub(super) mod session_tabs;
pub(super) mod sidebar;
pub(in crate::view) mod ssh_dialog;
pub(super) mod status;
pub(super) mod tabs;
pub(super) mod tooltip;
pub(super) mod window_controls;
pub(super) mod workspaces;

use crate::view::prelude::*;
use crate::view::shell::rail::{left_header, rail};
use crate::view::shell::sidebar::sidebar;
use crate::view::theme::sidebar_surface;

pub(super) fn left_column(state: &State, widths: crate::state::LayoutWidths, height: f32) -> El {
    // The same height the state clamps the session list against (`State::sidebar_height`);
    // rail pages fill the window without a status bar.
    let body_h = if state.page_fullscreen() {
        (height - crate::theme_tokens::APP_HEADER_H).max(0.0)
    } else {
        state.sidebar_height()
    };
    let left_w = (widths.rail + widths.sidebar).max(widths.rail);
    let header_w = if widths.sidebar > 0.0 {
        left_w
    } else {
        widths.rail
    };
    let mut column = col()
        .size(Size::Fixed(left_w), Size::Fixed(height))
        .fill(crate::view::glass::chrome(sidebar_surface()))
        .child(left_header(state, header_w));
    let mut body = row()
        .size(Size::Fixed(left_w), Size::Fixed(body_h))
        .fill(crate::view::glass::chrome(sidebar_surface()));
    if widths.rail > 0.0 {
        body = body.child(rail(state, body_h));
    }
    if widths.sidebar > 0.0 {
        body = body.child(sidebar(state, widths.sidebar, body_h));
    }
    column = column.child(body);
    column
}

pub(super) fn chat_lane_width(pane_w: f32) -> f32 {
    // Chat lane gutter: 12px default, 16px at 40rem+ (640px).
    let gutter = if pane_w >= 640.0 { 16.0 } else { 12.0 };
    (pane_w - gutter * 2.0).clamp(120.0, crate::theme_tokens::CHAT_MAX_WIDTH)
}
