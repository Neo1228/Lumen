//! The banner of a safe-mode window: everything that is off, and the way back.

use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::settings::fields::{BUTTON_H, action_button};
use crate::view::settings::metrics::TITLE_LINE_H_PX;
use crate::view::settings::rows::fixed_w;
use crate::view::shell::panes::{chat_bottom_reserve, chat_on_screen};
use crate::view::text::{text_width_px, wrap_to_width};
use crate::view::theme::{FS_BODY, fg_text};
use crate::view::widgets::popover_surface;
use crate::view::theme::{SPACE_MD};

/// Gap between the parts, and between the card and the edges around it.
const GAP: f32 = SPACE_MD;
/// The text wraps at this width, so the list of what is off is never cut.
const TEXT_MAX_W: f32 = 360.0;

/// A card in the corner above the status bar, where notices already appear, so no pane has to
/// give up room for it.
pub(super) fn safe_mode_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.safe_mode() {
        return None;
    }
    let button = state.offers_normal_restart().then(|| {
        action_button(
            state,
            "",
            "safe_mode.restart",
            "platform_cli.safe_mode.restart",
            State::restart_normally,
        )
    });
    let button_w = button.as_ref().map_or(0.0, |button| fixed_w(button) + GAP);
    let label = tr("platform_cli.safe_mode.banner");
    // The surface pads and borders its content on both sides.
    let inset = 2.0 * (GAP + 1.0);
    let text_w = (text_width_px(&label, FS_BODY, false).ceil() + GAP)
        .min(TEXT_MAX_W)
        .min(width - 2.0 * GAP - inset - button_w)
        .max(0.0);
    let lines = wrap_to_width(&label, FS_BODY, text_w, false);
    let text_h = lines.len().max(1) as f32 * TITLE_LINE_H_PX;
    let row_h = text_h.max(BUTTON_H);
    let card_w = text_w + button_w + inset;
    let card_h = row_h + inset;
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(text_h))
        .gap(0.0);
    for line in lines {
        text = text.child(
            El::text(line, FS_BODY, fg_text())
                .size(Size::Fixed(text_w), Size::Fixed(TITLE_LINE_H_PX)),
        );
    }
    let mut body = row()
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .align(Align::Center)
        .gap(GAP)
        .child(text);
    if let Some(button) = button {
        body = body.child(button);
    }
    let x = width - card_w - GAP;
    // Over the chat column it sits above the composer, never on it (as notifications do).
    let widths = state.layout_widths();
    let main_left = widths.rail + widths.sidebar;
    let lift = if chat_on_screen(state) && x + card_w > main_left && x < main_left + widths.main {
        chat_bottom_reserve(state, widths.main, height)
    } else {
        0.0
    };
    Some(
        popover_surface("safe_mode.banner")
            .role("status")
            .label(label)
            .size(Size::Fixed(card_w), Size::Fixed(card_h))
            .child(body)
            .absolute(x, height - lift - state.status_bar_h() - card_h - GAP),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_mode_banner_names_everything_that_is_off() {
        let label = tr("platform_cli.safe_mode.banner");
        for off in [
            "plugins",
            "MCP servers",
            "workspace hooks",
            "automations",
            "bots",
        ] {
            assert!(label.contains(off), "{off}: {label}");
        }
    }
}
