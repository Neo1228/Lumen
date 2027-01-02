//! A warning with its answers, above the thing it is about.

use crate::icons::{self, AppIcon};
use crate::theme_tokens::{RADIUS_SM, fg_u8};
use crate::view::is_hovered;
use crate::view::prelude::*;
use crate::view::text::{text_width_px, wrap_to_width};
use crate::view::theme::{
    ALPHA_HOVER, CONTROL_COMPACT, FS_SMALL, ICON_MD, LINE_H_SMALL, SPACE_LG, SPACE_MD, SPACE_XL,
    SPACE_XS, fg_text, over, reading_height, reading_line,
};
use crate::view::widgets::hairline;

/// One button of a [`warning_strip`].
pub(in crate::view) struct StripAction {
    pub(in crate::view) label: String,
    pub(in crate::view) key: &'static str,
    pub(in crate::view) ghost: bool,
    pub(in crate::view) press: fn(&mut State),
}

/// A warning on an amber-tinted strip with its actions on the right; `name` is its key and what
/// it is called. Returns its total height (row plus its bottom border) and the element.
pub(in crate::view) fn warning_strip(
    state: &State,
    width: f32,
    message: &str,
    (key, label): (&'static str, String),
    actions: Vec<StripAction>,
) -> (f32, El) {
    // Small button: 12px medium label, 8px side padding, 1px border, 24px tall.
    let widths: Vec<f32> = actions
        .iter()
        .map(|StripAction { label, .. }| (text_width_px(label, FS_SMALL, true) + 18.0).ceil())
        .collect();
    let actions_w: f32 = widths.iter().sum::<f32>() + 4.0 * actions.len().saturating_sub(1) as f32;
    let inner_w = (width - 32.0).max(80.0);
    let text_budget = (inner_w - 14.0 - 8.0 - 12.0 - actions_w).max(60.0);
    let lines = wrap_to_width(message, FS_SMALL, text_budget, true);
    let text_h = reading_height(FS_SMALL, lines.len()).max(24.0);
    let row_h = (text_h + 16.0).max(40.0);
    let total_h = row_h + 1.0;
    let amber = crate::view::brand::SEARCH_AMBER;
    let bg = over(amber.alpha(26), t().surface);
    let border = over(amber.alpha(51), bg);
    let icon_color = crate::view::brand::FIND_ICON_AMBER.get();
    let (outline_fill, outline_border) = if t().dark {
        (
            crate::view::brand::FIND_OUTLINE_FILL_DARK,
            crate::view::brand::FIND_OUTLINE_BORDER_DARK,
        )
    } else {
        (t().surface, t().border_raised)
    };
    let mut text_col = col()
        .size(Size::Fixed(text_budget), Size::Fixed(text_h))
        .gap(0.0)
        .justify(Justify::Center);
    let line_h = reading_line(FS_SMALL, lines.len());
    for line in lines {
        text_col = text_col.child(
            El::text(line, FS_SMALL, fg_text())
                .medium()
                .size(Size::Fixed(text_budget), Size::Fixed(line_h)),
        );
    }
    let mut actions_row = row()
        .size(Size::Fixed(actions_w), Size::Fixed(CONTROL_COMPACT))
        .gap(SPACE_XS)
        .align(Align::Center);
    for (action, w) in actions.into_iter().zip(widths) {
        let StripAction {
            label,
            key,
            ghost,
            press,
        } = action;
        let hovered = is_hovered(state, key);
        let mut btn = crate::view::widgets::press::Pressable::new(key, &label)
            .frame(row())
            .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
            .radius(RADIUS_SM)
            .center();
        if ghost {
            btn = btn.fill(if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            });
        } else {
            btn = btn
                .fill(if hovered {
                    over(t().text.alpha(12), outline_fill)
                } else {
                    outline_fill
                })
                .border(outline_border, 1.0);
        }
        actions_row = actions_row.child(
            btn.on_press(move |s: &mut State| press(s)).child(
                El::text(label, FS_SMALL, fg_text())
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(LINE_H_SMALL)),
            ),
        );
    }
    let left = row()
        .size(
            Size::Fixed((14.0 + 8.0 + text_budget).min(inner_w)),
            Size::Fixed(row_h - 16.0),
        )
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::icon(icons::svg(AppIcon::TriangleAlert), ICON_MD, icon_color)
                .size(Size::Fixed(ICON_MD), Size::Fixed(ICON_MD)),
        )
        .child(text_col);
    let banner = col()
        .key(key)
        .role("group")
        .label(label)
        .size(Size::Grow(1.0), Size::Fixed(total_h))
        .gap(0.0)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(row_h))
                .fill(bg)
                .padding(Edges::xy(SPACE_XL, SPACE_MD))
                .gap(SPACE_LG)
                .align(Align::Center)
                .child(left)
                .child(actions_row),
        )
        .child(hairline(border, 1.0));
    (total_h, banner)
}
