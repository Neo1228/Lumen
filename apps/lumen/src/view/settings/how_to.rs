//! "How to use" guide body of the Sharing pane: numbered steps (12px apart, 24px badge, 12px gap)
//! in one card body with 16px padding and no row rules.

use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::theme::RADIUS_PILL;
use crate::view::theme::{fg_text, muted, over, wash};
use crate::view::widgets::{fixed_label, fixed_label_medium, fixed_label_semibold};
use crate::view::theme::{FS_EMPHASIS, FS_SMALL, SPACE_LG, SPACE_XL};
use crate::view::theme::{SPACE_XS};
use crate::view::theme::FS_CAPTION;
use crate::view::theme::LINE_H_SMALL;

const BADGE_PX: f32 = 24.0;
const STEP_GAP_PX: f32 = SPACE_LG;
const BODY_PAD_PX: f32 = SPACE_XL;
const TITLE_H_PX: f32 = 20.0;
const DESC_H_PX: f32 = 17.0;

/// `color` at `percent` of its own opacity, composited over `base`.
fn faded(color: Color, percent: u32, base: Color) -> Color {
    let alpha = (u32::from(color.a) * percent / 100).min(255) as u8;
    over(wash(color, alpha), base)
}

fn step(number: usize, title: &str, desc: &str, text_w: f32) -> (El, f32) {
    let desc = tr(desc);
    let title_lines = crate::view::text::wrap_to_width(&tr(title), FS_EMPHASIS, text_w, true);
    let lines = crate::view::text::wrap_to_width(&desc, FS_SMALL, text_w, false);
    let title_h = TITLE_H_PX * title_lines.len().max(1) as f32;
    let desc_h = DESC_H_PX * lines.len().max(1) as f32;
    let text_h = title_h + 2.0 + desc_h;
    let mut title_col = col().size(Size::Fixed(text_w), Size::Fixed(title_h));
    for line in &title_lines {
        title_col = title_col.child(fixed_label_medium(line, FS_EMPHASIS, fg_text(), TITLE_H_PX));
    }
    // Wrapped description lines stack at the line height: the 2px gap belongs between the title
    // and the description only, not between lines of the same paragraph.
    let mut desc_col = col().size(Size::Fixed(text_w), Size::Fixed(desc_h));
    for line in &lines {
        desc_col = desc_col.child(fixed_label(line, FS_SMALL, muted(), DESC_H_PX));
    }
    let text = col()
        .size(Size::Grow(1.0), Size::Fixed(text_h))
        .gap(SPACE_XS)
        .child(title_col)
        .child(desc_col);
    let card = t().surface_raised;
    let badge = row()
        .size(Size::Fixed(BADGE_PX), Size::Fixed(BADGE_PX))
        .radius(RADIUS_PILL)
        .fill(faded(t().fill, 30, card))
        .border(faded(t().border, 60, card), 1.0)
        .center()
        .child(fixed_label_semibold(
            &number.to_string(),
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ));
    let item = row()
        .size(Size::Grow(1.0), Size::Fixed(text_h.max(BADGE_PX)))
        .gap(STEP_GAP_PX)
        .child(badge)
        .child(text);
    (item, text_h.max(BADGE_PX))
}

/// One card row holding the numbered `steps` (title, description).
/// `card_w` is the card's inner width (page column minus the card padding and border).
pub(super) fn how_to_row(steps: &[(&str, &str)], card_w: f32) -> El {
    let text_w = (card_w - BADGE_PX - STEP_GAP_PX).max(120.0);
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(0.0))
        .gap(STEP_GAP_PX);
    let mut height = 2.0 * BODY_PAD_PX;
    for (index, (title, desc)) in steps.iter().enumerate() {
        let (item, h) = step(index + 1, title, desc, text_w);
        height += h + if index > 0 { STEP_GAP_PX } else { 0.0 };
        body = body.child(item);
    }
    body.size(Size::Grow(1.0), Size::Fixed(height))
        .padding(Edges::xy(0.0, BODY_PAD_PX))
}
