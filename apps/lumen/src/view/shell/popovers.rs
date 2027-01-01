//! Popovers of the workspace features: the quick-commands menu and the ports panel, plus the
//! quick-commands button of the terminal header.

use crate::icons::{self, AppIcon};
use crate::state::NavOverlay;
use crate::theme_tokens::fg_u8;
use crate::view::chat::metrics::{five_numbers, miss_cost, miss_reason};
use crate::view::dialog_scroll::{DIALOG_MARGIN, Fitted, fit_panel};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, format_tokens, text_width_px, wrap_to_width};
use crate::view::theme::{ALPHA_HALF, ALPHA_TINT, ICON_XL, RADIUS_XS};
use crate::view::theme::{FS_CAPTION, FS_BODY, FS_SMALL, MENU_SCRIM_ALPHA, RADIUS_MD, RADIUS_SM, STATUS_H, TOPBAR_H, dim, edges, fg_text, header_surface, muted, over, red};
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::widgets::controls::{
    Button, ButtonSize, ButtonSpec, ButtonVariant, IconButtonSpec,
};
use crate::view::widgets::{
    ElExt, fixed_label, fixed_label_medium, fixed_label_semibold, ghost_hover_fill, is_hovered,
    modal_overlay, popover_surface_on, scrim, spacer,
};
use lumen_i18n::Arg;

mod accounts;
mod attention;
mod ports;
mod resources;
mod ssh;
mod status;
mod usage;
use accounts::accounts_panel;
use attention::attention_panel;
use ports::ports_panel;
use resources::resources_panel;
use ssh::ssh_panel;
pub(in crate::view) use status::quick_commands_button;
use status::{caffeinate_panel, status_popover, status_text_row};
use usage::usage_panel;
use crate::view::theme::{CONTROL};
use crate::view::theme::{SPACE_SM, HAIRLINE};

/// The open popover (quick menu or ports panel), if one is.
pub(in crate::view) fn nav_popover_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    match state.nav_overlay() {
        NavOverlay::QuickMenu => Some(crate::view::shell::quick_menu::overlay(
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

const ROW_H: f32 = CONTROL;
const PAD: f32 = SPACE_SM + HAIRLINE;

/// The height to hand [`fit_panel`] so that a popover ends 8px below the title bar and 8px
/// above the status bar.
fn popover_room(height: f32) -> f32 {
    height - TOPBAR_H - STATUS_H - 16.0 + 2.0 * DIALOG_MARGIN
}

/// A status-bar panel: it opens above the bar.
fn menu_surface(key: &str) -> El {
    popover_surface_on(key, crate::view::widgets::enter::Side::Top).clip()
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
