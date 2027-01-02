//! Measured text: fixed-width labels, badge pills and keycaps.

use super::keys;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, text_width_px_weight, wrap_to_width};
use crate::view::theme::{ICON_SM, RADIUS_XS, reading_height, reading_line};

/// Quick Open footer keycap: a pill in the muted tone with 11px medium text.
pub(in crate::view) fn keycap(key: &str) -> El {
    keys::key_cap(key, keys::KeyStyle::pill())
}

/// One line that takes its own width at a fixed height.
pub(in crate::view) fn text_line(text: impl Into<String>, size: f32, color: Color, h: f32) -> El {
    let text = text.into();
    let h = h.max(line_box(&text, size));
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(h))
}

/// One line cut to `width` with an ellipsis, in a box of that width.
pub(in crate::view) fn fitted_line(text: &str, size: f32, color: Color, width: f32, h: f32) -> El {
    let h = h.max(line_box(text, size));
    El::text(fit_text(text, size, width, false), size, color)
        .size(Size::Fixed(width), Size::Fixed(h))
}

/// `text` wrapped to `width`, one box of `line_h` per line, with the height of the block. Each box
/// is as wide as its words, so a line that ends in an ellipsis is not read as a cut one.
pub(in crate::view) fn paragraph(
    text: &str,
    size: f32,
    color: Color,
    width: f32,
    line_h: f32,
) -> (El, f32) {
    let lines = wrap_to_width(text, size, width, false);
    let line_h = line_h.max(reading_line(size, lines.len()));
    let height = lines.len() as f32 * line_h;
    let mut block = col().size(Size::Fixed(width), Size::Fixed(height));
    for line in lines {
        let w = (text_width_px(&line, size, false) + 1.0).min(width);
        block = block.child(El::text(line, size, color).size(Size::Fixed(w), Size::Fixed(line_h)));
    }
    (block, height)
}

/// [`paragraph`] of help text cut to `max` lines, the last one ending in an ellipsis.
pub(in crate::view) fn clamped_paragraph(
    text: &str,
    size: f32,
    color: Color,
    width: f32,
    max: usize,
) -> (El, f32) {
    let mut lines = wrap_to_width(text, size, width, false);
    if lines.len() > max {
        let rest = lines.split_off(max.saturating_sub(1)).join(" ");
        lines.push(fit_text(&rest, size, width, false));
    }
    let (height, line_h) = (
        reading_height(size, lines.len()),
        reading_line(size, lines.len()),
    );
    let block = col().size_px(width, height).children(
        lines
            .iter()
            .map(|line| fixed_label(line, size, color, line_h)),
    );
    (block, height)
}

/// A label's box is never shorter than the line it draws.
fn line_box(text: &str, size: f32) -> f32 {
    lumen_framework::scale::line_height(lumen_framework::scale::drawn_size(text, size))
}

/// Regular label sized to its measured width (+1px slack) and fixed height `h`.
pub(in crate::view) fn fixed_label(text: &str, size: f32, color: Color, h: f32) -> El {
    let h = h.max(line_box(text, size));
    El::text(text, size, color).size(
        Size::Fixed(text_width_px(text, size, false)),
        Size::Fixed(h),
    )
}

/// Medium-weight label measured at its medium width (matches the painted run).
pub(in crate::view) fn fixed_label_medium(text: &str, size: f32, color: Color, h: f32) -> El {
    let h = h.max(line_box(text, size));
    El::text(text, size, color).medium().size(
        Size::Fixed(text_width_px_weight(
            text,
            size,
            lumen_framework::FontWeight::Medium,
        )),
        Size::Fixed(h),
    )
}

/// [`fixed_label`] on the line the scale gives its size.
pub(in crate::view) fn line_label(text: &str, size: f32, color: Color) -> El {
    fixed_label(text, size, color, line_box(text, size))
}

/// [`fixed_label_medium`] on the line the scale gives its size.
pub(in crate::view) fn line_label_medium(text: &str, size: f32, color: Color) -> El {
    fixed_label_medium(text, size, color, line_box(text, size))
}

/// [`fixed_label_semibold`] on the line the scale gives its size.
pub(in crate::view) fn line_label_semibold(text: &str, size: f32, color: Color) -> El {
    fixed_label_semibold(text, size, color, line_box(text, size))
}

/// Width of a [`badge_pill`], measured with the weight it paints and symmetric padding.
pub(in crate::view) fn badge_pill_width(
    label: &str,
    font: f32,
    medium: bool,
    pad_x: f32,
    dot: bool,
) -> f32 {
    let text_w = if medium {
        text_width_px_weight(label, font, lumen_framework::FontWeight::Medium) + 1.0
    } else {
        text_width_px(label, font, false) + 1.0
    };
    let dot_w = if dot { 6.0 + 6.0 } else { 0.0 };
    (text_w + dot_w + 2.0 * pad_x).ceil()
}

/// Shared compact pill/badge: measured text in a fixed-height row with symmetric horizontal
/// padding and vertical centring, optional leading 6px dot and hairline border.
#[allow(clippy::too_many_arguments, reason = "shared badge geometry")]
pub(in crate::view) fn badge_pill(
    label: &str,
    font: f32,
    medium: bool,
    fg: Color,
    fill: Color,
    border: Option<(Color, f32)>,
    pad_x: f32,
    height: f32,
    radius: f32,
    dot: Option<Color>,
) -> El {
    let has_dot = dot.is_some();
    let total_w = badge_pill_width(label, font, medium, pad_x, has_dot);
    badge_pill_sized(
        label, font, medium, fg, fill, border, pad_x, height, radius, total_w, dot,
    )
}

/// [`badge_pill`] at an explicit width; the caller fits `label` into `width - 2*pad_x`.
#[allow(clippy::too_many_arguments, reason = "shared badge geometry")]
pub(in crate::view) fn badge_pill_sized(
    label: &str,
    font: f32,
    medium: bool,
    fg: Color,
    fill: Color,
    border: Option<(Color, f32)>,
    pad_x: f32,
    height: f32,
    radius: f32,
    width: f32,
    dot: Option<Color>,
) -> El {
    let has_dot = dot.is_some();
    let total_w = width;
    let text_w = if medium {
        text_width_px_weight(label, font, lumen_framework::FontWeight::Medium) + 1.0
    } else {
        text_width_px(label, font, false) + 1.0
    };
    let line_h = text_line_height(font, height);
    let mut row_el = row()
        .size(Size::Fixed(total_w), Size::Fixed(height))
        .radius(radius)
        .fill(fill)
        .padding(Edges::xy(pad_x, 0.0))
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(if has_dot { 6.0 } else { 0.0 });
    if let Some((border_color, border_w)) = border {
        row_el = row_el.border(border_color, border_w);
    }
    if let Some(dot_color) = dot {
        row_el = row_el.child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .radius(RADIUS_XS)
                .fill(dot_color),
        );
    }
    let mut text_el =
        El::text(label.to_owned(), font, fg).size(Size::Fixed(text_w), Size::Fixed(line_h));
    if medium {
        text_el = text_el.medium();
    }
    row_el.child(text_el)
}

/// Compact glyph badge: optional leading icon plus 11px medium text fitted to `max_w`, all centred
/// with symmetric padding.
#[allow(clippy::too_many_arguments, reason = "shared badge geometry")]
pub(in crate::view) fn badge_pill_glyph(
    label: &str,
    font: f32,
    glyph: Option<(&'static str, Color)>,
    fg: Color,
    fill: Color,
    border: Option<(Color, f32)>,
    pad_x: f32,
    height: f32,
    radius: f32,
    max_w: f32,
) -> El {
    let glyph_w = if glyph.is_some() { 12.0 + 4.0 } else { 0.0 };
    let room = (max_w - 2.0 * pad_x - glyph_w).max(12.0);
    let shown = fit_text(label, font, room, true);
    let text_w = text_width_px_weight(&shown, font, lumen_framework::FontWeight::Medium) + 1.0;
    // The whole label stays readable to assistive tech when the glyphs are cut.
    let mut el = row()
        .label(label)
        .size(
            Size::Fixed(text_w + glyph_w + 2.0 * pad_x),
            Size::Fixed(height),
        )
        .fill(fill)
        .radius(radius)
        .padding(Edges::xy(pad_x, 0.0))
        .gap(if glyph.is_some() { 4.0 } else { 0.0 })
        .align(Align::Center)
        .justify(Justify::Center);
    if let Some((border_color, border_w)) = border {
        el = el.border(border_color, border_w);
    }
    if let Some((key, color)) = glyph {
        el = el.child(El::icon(key, ICON_SM, color));
    }
    el.child(El::text(shown, font, fg).medium().size(
        Size::Fixed(text_w),
        Size::Fixed(lumen_framework::scale::line_height(font)),
    ))
}

/// Line box for a single-line text control: clamped to the 1.3–1.7 font ratio band and never
/// taller than the control box, so vertical centring leaves equal slack above and below.
pub(in crate::view) fn text_line_height(font: f32, box_h: f32) -> f32 {
    lumen_framework::scale::line_height(font).min(box_h)
}

/// Label sized from the face it is painted with: the width follows `weight`.
pub(in crate::view) fn sized_label(
    text: impl Into<String>,
    size: f32,
    color: Color,
    h: f32,
    weight: lumen_framework::FontWeight,
) -> El {
    let text = text.into();
    let h = h.max(line_box(&text, size));
    let width = text_width_px_weight(&text, size, weight) + 1.0;
    El::text(text, size, color)
        .weight(weight)
        .size(Size::Fixed(width), Size::Fixed(h))
}

/// Semibold label measured at semibold width.
pub(in crate::view) fn fixed_label_semibold(text: &str, size: f32, color: Color, h: f32) -> El {
    let h = h.max(line_box(text, size));
    El::text(text, size, color)
        .semibold()
        .size(Size::Fixed(text_width_px(text, size, true)), Size::Fixed(h))
}
