//! The quiet banner of a safe-mode window: what is off, and the way back.

use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::settings::fields::{BUTTON_H, action_button};
use crate::view::settings::metrics::TITLE_LINE_H_PX;
use crate::view::settings::rows::fixed_w;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_BODY, fg_text};
use crate::view::widgets::popover_surface;

/// Gap between the parts, and between the card and the edges around it.
const GAP: f32 = 8.0;

/// A card in the corner above the status bar, where notices already appear, so no pane has to
/// give up room for it.
pub(super) fn safe_mode_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.safe_mode() {
        return None;
    }
    let button = action_button(
        state,
        "",
        "safe_mode.restart",
        "platform_cli.safe_mode.restart",
        State::restart_normally,
    );
    let button_w = fixed_w(&button);
    let label = tr("platform_cli.safe_mode.banner");
    // The surface pads and borders its content on both sides.
    let inset = 2.0 * (GAP + 1.0);
    let text_w = (text_width_px(&label, FS_BODY, false) + GAP)
        .ceil()
        // Room for the fitter, which keeps a margin before it cuts.
        .max(0.0)
        .min(width - 2.0 * GAP - inset - GAP - button_w)
        .max(0.0);
    let card_w = text_w + GAP + button_w + inset;
    let card_h = BUTTON_H + inset;
    Some(
        popover_surface("safe_mode.banner")
            .role("status")
            .size(Size::Fixed(card_w), Size::Fixed(card_h))
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
                    .align(Align::Center)
                    .gap(GAP)
                    .child(
                        El::text(fit_text(&label, FS_BODY, text_w, false), FS_BODY, fg_text())
                            .size(Size::Fixed(text_w), Size::Fixed(TITLE_LINE_H_PX)),
                    )
                    .child(button),
            )
            .absolute(
                width - card_w - GAP,
                height - state.status_bar_h() - card_h - GAP,
            ),
    )
}
