//! The quoted-prompt card.

use super::labels::fixed_label;
use crate::view::prelude::*;
use crate::view::theme::fg_text;
use crate::view::theme::{RADIUS_MD, SPACE_MD};

/// Shared quoted-prompt card used by Settings "Try it" sections: wrapped text lines beside a
/// trailing action icon, vertically centred with symmetric padding and no border slack.
#[allow(
    clippy::too_many_arguments,
    reason = "card geometry is explicit at the call site"
)]
pub(in crate::view) fn prompt_card(
    lines: &[String],
    font: f32,
    line_h: f32,
    pad_x: f32,
    pad_y: f32,
    fill: Color,
    border: Color,
    trailing: El,
) -> El {
    let text_h = line_h * lines.len().max(1) as f32;
    let content_h = text_h.max(24.0);
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(text_h))
        .justify(Justify::Center);
    for line in lines {
        text = text.child(fixed_label(line, font, fg_text(), line_h));
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(content_h + 2.0 * pad_y))
        .align(Align::Center)
        .gap(SPACE_MD)
        .radius(RADIUS_MD)
        .padding(Edges::xy(pad_x, pad_y))
        .fill(fill)
        .border(border, 1.0)
        .child(text)
        .child(trailing)
}
