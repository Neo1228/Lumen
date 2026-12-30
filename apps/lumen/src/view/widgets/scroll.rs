//! Scrollbar thumbs.

use crate::view::prelude::*;
use crate::view::theme::{muted, wash};

/// Which scrollbar style a thumb follows.
#[derive(Clone, Copy)]
pub(in crate::view) enum ScrollThumb {
    /// `shared/styles/scrollbar-sleek.css`: 12px lane, `3px` transparent border, so a 6px square
    /// thumb tinted `muted-foreground` at 28%.
    Sleek,
    /// `ui/scroll-area.tsx:46-64`: `w-3 p-px border-l`, a 9px `rounded-full` thumb at
    /// `bg-muted-foreground/40`, track inset `py-2` (8px) top and bottom.
    Radix,
}

/// A scrollbar thumb whose 12px lane starts at `lane_x`. `track_y`/`track_h` bound the travel.
pub(in crate::view) fn scroll_thumb(
    kind: ScrollThumb,
    lane_x: f32,
    track_y: f32,
    track_h: f32,
    thumb_h: f32,
    thumb_y: f32,
) -> El {
    let m = muted();
    let (x, w, radius, alpha) = match kind {
        ScrollThumb::Sleek => (lane_x + 3.0, 6.0, 0.0, 71),
        ScrollThumb::Radix => (lane_x + 2.0, 9.0, 4.5, 102),
    };
    let travel = (track_h - thumb_h).max(0.0);
    // Whole pixels: the thumb length and offset follow the scroll fraction, the paint does not.
    row()
        .size(Size::Fixed(w), Size::Fixed(thumb_h.round()))
        .absolute(x.round(), (track_y + thumb_y.clamp(0.0, travel)).round())
        .fill(wash(m, alpha))
        .radius(radius)
}

/// Thumb length for a viewport showing `visible` of `total`, minimum 28px (`min-height: 28px`).
pub(in crate::view) fn thumb_len(track_h: f32, visible: f32, total: f32) -> f32 {
    (track_h * visible / total.max(visible).max(1.0)).clamp(28.0_f32.min(track_h), track_h)
}
