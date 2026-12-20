//! `shadow-xs` under a settings group card: `0 1px 2px 0 rgb(0 0 0 / 0.05)`.
//!
//! The UI crate has no blur primitive, so the soft edge is a few stacked translucent rounded
//! rects, outermost first, each a little less expanded than the one before. The profile follows a
//! gaussian of sigma 1 px on a rect shifted 1 px down: 1/255 at 2 px out, 4/255 at 1 px out,
//! 9/255 at the card edge, rising to the 12-13/255 (0.05) peak under the card, where the opaque
//! card hides it.

#![allow(
    dead_code,
    reason = "drawn by the group card builder once fixup.d/settings_a-card-shadow-tile-switch.md is applied"
)]

use crate::view::prelude::*;

/// Expansion in px and alpha (out of 255) of each layer, outermost first.
const LAYERS: [(f32, u8); 6] = [(2.0, 1), (1.5, 1), (1.0, 2), (0.5, 2), (0.0, 3), (-0.5, 3)];

/// Offset of the shadow below the card (`0 1px`).
const OFFSET_Y: f32 = 1.0;

/// The shadow layers of a `w` x `h` card of corner `radius`, placed for a parent whose content
/// box starts at the card's top-left. Add them to the parent before the card so the card covers
/// them.
pub(in crate::view) fn layers(w: f32, h: f32, radius: f32) -> Vec<El> {
    LAYERS
        .iter()
        .map(|&(grow, alpha)| {
            row()
                .size(Size::Fixed(w + 2.0 * grow), Size::Fixed(h + 2.0 * grow))
                .absolute(-grow, OFFSET_Y - grow)
                .radius((radius + grow).max(0.0))
                .fill(Color::rgba(0, 0, 0, alpha))
        })
        .collect()
}

/// `card` with its `shadow-xs` behind it. The wrapper is exactly the card's size; the shadow
/// lies outside it, so layout is unchanged. Absolute children paint over in-flow ones, so the
/// card is placed absolutely too, after the layers.
pub(in crate::view) fn with_shadow(card: El, w: f32, h: f32, radius: f32) -> El {
    let mut wrapper = col().size(Size::Fixed(w), Size::Fixed(h));
    for layer in layers(w, h, radius) {
        wrapper = wrapper.child(layer);
    }
    wrapper.child(card.absolute(0.0, 0.0))
}
