//! Key caps and key combinations.

use crate::theme_tokens::mix;
use crate::view::prelude::*;
use crate::view::text::text_width_px_weight;
use crate::view::theme::{
    ALPHA_STRONG, CONTROL_COMPACT, FS_CAPTION, FS_SMALL, LINE_H_BODY, RADIUS_PILL, RADIUS_XS,
    SPACE_MD, SPACE_SM, fg_text, muted, over, wash,
};

/// Look of one key cap.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct KeyStyle {
    pub height: f32,
    pub font: f32,
    pub radius: f32,
    /// Horizontal padding on each side of the glyphs.
    pub pad_x: f32,
    pub min_width: f32,
    pub fill: Color,
    pub border: Color,
    pub ink: Color,
}

impl KeyStyle {
    /// The rounded footer pill.
    pub(in crate::view) fn pill() -> Self {
        Self {
            height: LINE_H_BODY,
            font: FS_CAPTION,
            radius: RADIUS_PILL,
            pad_x: SPACE_MD,
            min_width: 0.0,
            fill: wash(t().text_muted, 24),
            border: over(t().border, t().surface_raised),
            ink: fg_text(),
        }
    }

    /// The cap of the landing page's shortcut hints: at least 24px wide with 6px sides.
    pub(in crate::view) fn landing() -> Self {
        Self {
            height: CONTROL_COMPACT,
            font: FS_SMALL,
            radius: RADIUS_XS,
            pad_x: SPACE_SM,
            min_width: 24.0,
            fill: wash(t().fill, 178),
            border: wash(t().border, ALPHA_STRONG),
            ink: muted(),
        }
    }

    /// The cap of the shortcut list in Settings.
    pub(in crate::view) fn shortcut_list(height: f32) -> Self {
        let card = t().surface_raised;
        Self {
            height,
            font: FS_SMALL,
            radius: RADIUS_XS,
            pad_x: SPACE_SM,
            min_width: 24.0,
            fill: mix(t().fill, card, 70.0),
            border: over(t().border, card),
            ink: muted(),
        }
    }

    pub(in crate::view) fn width(&self, key: &str) -> f32 {
        (text_width_px_weight(key, self.font, lumen_framework::FontWeight::Medium)
            + 1.0
            + 2.0 * self.pad_x)
            .max(self.min_width)
            .ceil()
    }
}

/// One key cap.
pub(in crate::view) fn key_cap(key: &str, style: KeyStyle) -> El {
    let width = style.width(key);
    let line = lumen_framework::scale::line_height(style.font);
    row()
        .size(Size::Fixed(width), Size::Fixed(style.height))
        .fill(style.fill)
        .border(style.border, 1.0)
        .radius(style.radius.min(style.height / 2.0))
        .center()
        .child(El::text(key, style.font, style.ink).medium().size(
            Size::Fixed(
                text_width_px_weight(key, style.font, lumen_framework::FontWeight::Medium) + 1.0,
            ),
            Size::Fixed(line),
        ))
}
