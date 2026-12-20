//! Form-field chrome shared by settings and dialog inputs.

use crate::view::prelude::*;

/// Wrap a focused text field in a 3px `--ring/50` outer ring, as `input.tsx`'s
/// `focus-visible:ring-[3px] focus-visible:ring-ring/50` paints outside the 1px border.
pub(in crate::view) fn input_frame(field: El, width: f32, height: f32, radius: f32) -> El {
    let ring = row()
        .size(Size::Fixed(width + 6.0), Size::Fixed(height + 6.0))
        .absolute(-3.0, -3.0)
        .border(Color::rgba(t().ring.r, t().ring.g, t().ring.b, 128), 3.0)
        .radius(radius + 3.0);
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .child(ring)
        .child(field)
}
