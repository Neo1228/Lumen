//! "How to use" guide body shared by the Sharing, Share skills and Orchestration panes: numbered
//! steps (`space-y-3`, 24px badge, 12px gap) and an optional full-width "open" button, all in one
//! card body with `py-4` padding and no row rules.

use crate::icons::{self, AppIcon};
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::theme::{ICON_LG, RADIUS_PILL, RADIUS_SM};
use crate::view::theme::{fg_text, muted, over, wash};
use crate::view::widgets::{fixed_label, fixed_label_medium, fixed_label_semibold};

const BADGE_PX: f32 = 24.0;
const STEP_GAP_PX: f32 = 12.0;
const BODY_PAD_PX: f32 = 16.0;
const TITLE_H_PX: f32 = 20.0;
const DESC_H_PX: f32 = 17.0;
const OPEN_ICON_PX: f32 = 32.0;
const OPEN_PAD_X_PX: f32 = 16.0;
const OPEN_PAD_Y_PX: f32 = 12.0;

/// The "open" button under the steps: tile icon, title, description and an arrow.
pub(super) struct OpenButton<'a> {
    pub key: String,
    pub title: &'a str,
    pub description: &'a str,
    pub icon: AppIcon,
    pub on_press: fn(&mut State),
}

/// `color` at `percent` of its own opacity, composited over `base`.
fn faded(color: Color, percent: u32, base: Color) -> Color {
    let alpha = (u32::from(color.a) * percent / 100).min(255) as u8;
    over(wash(color, alpha), base)
}

fn step(number: usize, title: &str, desc: &str, text_w: f32) -> (El, f32) {
    let desc = tr(desc);
    let title_lines = crate::view::text::wrap_to_width(&tr(title), 14.0, text_w, true);
    let lines = crate::view::text::wrap_to_width(&desc, 12.5, text_w, false);
    let title_h = TITLE_H_PX * title_lines.len().max(1) as f32;
    let desc_h = DESC_H_PX * lines.len().max(1) as f32;
    let text_h = title_h + 2.0 + desc_h;
    let mut title_col = col().size(Size::Fixed(text_w), Size::Fixed(title_h));
    for line in &title_lines {
        title_col = title_col.child(fixed_label_medium(line, 14.0, fg_text(), TITLE_H_PX));
    }
    // Wrapped description lines stack at the line height: the 2px gap belongs between the title
    // and the description only, not between lines of the same paragraph.
    let mut desc_col = col().size(Size::Fixed(text_w), Size::Fixed(desc_h));
    for line in &lines {
        desc_col = desc_col.child(fixed_label(line, 12.5, muted(), DESC_H_PX));
    }
    let text = col()
        .size(Size::Grow(1.0), Size::Fixed(text_h))
        .gap(2.0)
        .child(title_col)
        .child(desc_col);
    let card = t().card;
    let badge = row()
        .size(Size::Fixed(BADGE_PX), Size::Fixed(BADGE_PX))
        .radius(RADIUS_PILL)
        .fill(faded(t().secondary, 30, card))
        .border(faded(t().border, 60, card), 1.0)
        .center()
        .child(fixed_label_semibold(
            &number.to_string(),
            11.0,
            muted(),
            16.0,
        ));
    let item = row()
        .size(Size::Grow(1.0), Size::Fixed(text_h.max(BADGE_PX)))
        .gap(STEP_GAP_PX)
        .child(badge)
        .child(text);
    (item, text_h.max(BADGE_PX))
}

/// One card row holding the numbered `steps` (title, description) and the optional `open` button.
/// `card_w` is the card's inner width (page column minus the card padding and border).
pub(super) fn how_to_row(steps: &[(&str, &str)], open: Option<OpenButton<'_>>, card_w: f32) -> El {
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
    if let Some(open) = open {
        let (button, h) = open_button(&open, card_w);
        height += h + BODY_PAD_PX;
        body = body.child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(h + BODY_PAD_PX - STEP_GAP_PX))
                .padding(Edges {
                    left: 0.0,
                    top: BODY_PAD_PX - STEP_GAP_PX,
                    right: 0.0,
                    bottom: 0.0,
                })
                .child(button),
        );
    }
    body.size(Size::Grow(1.0), Size::Fixed(height))
        .padding(Edges::xy(0.0, BODY_PAD_PX))
}

fn open_button(open: &OpenButton<'_>, card_w: f32) -> (El, f32) {
    let card = t().card;
    let desc = tr(open.description);
    let text_w =
        (card_w - 2.0 * OPEN_PAD_X_PX - 2.0 - OPEN_ICON_PX - 2.0 * STEP_GAP_PX - 16.0).max(120.0);
    let title_lines = crate::view::text::wrap_to_width(&tr(open.title), 14.0, text_w, true);
    let lines = crate::view::text::wrap_to_width(&desc, 12.5, text_w, false);
    let title_h = TITLE_H_PX * title_lines.len().max(1) as f32;
    let desc_h = DESC_H_PX * lines.len().max(1) as f32;
    let text_h = title_h + 2.0 + desc_h;
    let h = text_h.max(OPEN_ICON_PX) + 2.0 * OPEN_PAD_Y_PX + 2.0;
    let mut title_col = col().size(Size::Fixed(text_w), Size::Fixed(title_h));
    for line in &title_lines {
        title_col = title_col.child(fixed_label_medium(line, 14.0, fg_text(), TITLE_H_PX));
    }
    let mut desc_col = col().size(Size::Fixed(text_w), Size::Fixed(desc_h));
    for line in &lines {
        desc_col = desc_col.child(fixed_label(line, 12.5, muted(), DESC_H_PX));
    }
    let text = col()
        .size(Size::Grow(1.0), Size::Fixed(text_h))
        .gap(2.0)
        .child(title_col)
        .child(desc_col);
    let on_press = open.on_press;
    let tile = row()
        .size(Size::Fixed(OPEN_ICON_PX), Size::Fixed(OPEN_ICON_PX))
        .radius(RADIUS_SM)
        .fill(t().background)
        .border(faded(t().border, 100, t().background), 1.0)
        .center()
        .child(El::icon(icons::svg(open.icon), ICON_LG, muted()));
    let button = crate::view::widgets::press::Pressable::new(open.key.clone(), tr(open.title))
        .frame(row())
        .size(Size::Grow(1.0), Size::Fixed(h))
        .align(Align::Center)
        .gap(STEP_GAP_PX)
        .radius(RADIUS_SM)
        .padding(Edges::xy(OPEN_PAD_X_PX, 0.0))
        .fill(faded(t().secondary, 20, card))
        .border(faded(t().border, 60, card), 1.0)
        .on_press(move |s: &mut State| on_press(s))
        .child(tile)
        .child(text)
        .child(El::icon(
            icons::svg(AppIcon::ChevronRight),
            ICON_LG,
            muted(),
        ));
    (button, h)
}
