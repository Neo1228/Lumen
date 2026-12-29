//! The first-run form of the empty chat: three tasks to start with one press, under a line that
//! says typing works too.

use crate::theme_tokens::SPACE_MD;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{FS_MD, FS_SMALL, LINE_H_SMALL, fg_text, muted};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{blank, fixed_label, sized_label};
use lumen_framework::FontWeight;
use lumen_state::Starter;

/// The heading's line, as in the plain empty state.
const TITLE_H: f32 = 20.0;
const BUTTON_GAP: f32 = SPACE_MD;
const BUTTON_MAX_W: f32 = 320.0;

/// The block and its height, `chat_w` wide.
pub(super) fn item(state: &State, chat_w: f32, starters: &[Starter]) -> (f32, El) {
    let heading = tr("chat.empty.heading");
    let hint = wrap_to_width(
        &tr("ui_polish.starter.hint"),
        FS_SMALL,
        chat_w - 24.0,
        false,
    );
    let buttons = starters.len() as f32 * (ButtonSize::Md32.height() + BUTTON_GAP);
    let height = 24.0 + TITLE_H + 8.0 + hint.len() as f32 * LINE_H_SMALL + 12.0 + buttons + 12.0;
    let width = (chat_w - 24.0).clamp(160.0, BUTTON_MAX_W);
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Center)
        .child(blank(24.0))
        .child(sized_label(
            &heading,
            FS_MD,
            fg_text(),
            TITLE_H,
            FontWeight::Medium,
            false,
        ))
        .child(blank(8.0));
    for line in hint {
        block = block.child(fixed_label(&line, FS_SMALL, muted(), LINE_H_SMALL));
    }
    block = block.child(blank(12.0));
    for starter in starters.iter().copied() {
        let label = starter.label();
        let font = ButtonSize::Md32.font();
        let shown = fit_text(&label, font, width - 24.0, false);
        let natural = text_width_px(&shown, font, false) + 24.0;
        block = block
            .child(
                Button::new(
                    ButtonSpec::new(starter.key(), &shown)
                        .name(&label)
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Md32)
                        .width(width.max(natural.ceil())),
                )
                .on_press(move |s: &mut State| s.run_starter(starter))
                .build(state),
            )
            .child(blank(BUTTON_GAP));
    }
    (height, block)
}
