//! Shared settings/section card surfaces.

use crate::view::prelude::*;
use crate::view::theme::over;

/// A standard settings group card: `radius 14`, 1px `border/over card`, `card` fill, clipped.
/// Callers add their own padding, rows and fixed size.
pub(in crate::view) fn group_card(
    key: impl Into<String>,
    title: &str,
    width: f32,
    height: f32,
) -> El {
    col()
        .key(key)
        .role("group")
        .label(title.to_owned())
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .radius(crate::view::settings::metrics::CARD_RADIUS_PX)
        .gap(0.0)
        .clip()
}

/// Add `shadow-xs` behind an already-built card element.
pub(in crate::view) fn shadow_card(card: El, width: f32, height: f32, radius: f32) -> El {
    super::shadow::with_shadow(card, width, height, radius)
}
