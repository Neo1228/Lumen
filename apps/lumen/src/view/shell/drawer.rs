//! The inspector as a drawer over the main pane, for windows too narrow for a fourth column.

use crate::view::i18n::tr;
use crate::view::lift;
use crate::view::prelude::*;
use crate::view::theme::{Elevation, sidebar_surface};
use crate::view::widgets::enter::{self, Side};
use crate::view::widgets::{overlay_root, scrim};

/// Scrim alpha: enough to show the chat is behind the panel, not enough to hide it.
const DRAWER_SCRIM_ALPHA: u8 = 90;

/// The drawer and its scrim, covering `area_h` below `top`; a press outside the panel closes it.
pub(in crate::view) fn inspector_drawer(
    panel: El,
    width: f32,
    panel_w: f32,
    top: f32,
    area_h: f32,
) -> El {
    let rtl = crate::view::i18n::is_rtl();
    let x = if rtl { 0.0 } else { width - panel_w };
    let edge = if rtl { Side::Left } else { Side::Right };
    overlay_root(width, area_h)
        .absolute(0.0, top)
        .child(scrim(
            "inspector.drawer.scrim",
            &tr("shell.header.toggle_inspector"),
            width,
            area_h,
            DRAWER_SCRIM_ALPHA,
            State::toggle_inspector,
        ))
        .child(
            col()
                .size(Size::Fixed(panel_w), Size::Fixed(area_h))
                .fill(sidebar_surface())
                .shadow(Elevation::Raised.shadow())
                .enter(enter::drawer("inspector.drawer", edge))
                .child(panel)
                .absolute(x, 0.0),
        )
        .raise(lift::PANEL)
}
