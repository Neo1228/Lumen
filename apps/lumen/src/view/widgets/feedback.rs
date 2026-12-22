//! Failure states. Empty and loading states live in [`super::states`].

use crate::theme_tokens::mix_alpha;
use crate::view::prelude::*;
use crate::view::text::wrap_to_width;
use crate::view::theme::{FS_SMALL, RADIUS_MD, red};

const LINE_H: f32 = 17.0;

/// A bordered box of failure text, announced as an alert when it appears. Returns the box and
/// its height.
pub(in crate::view) fn error_box(lines: &[String], width: f32) -> (El, f32) {
    let inner = (width - 24.0).max(40.0);
    let mut wrapped: Vec<String> = Vec::new();
    for text in lines {
        wrapped.extend(wrap_to_width(text, FS_SMALL, inner, false));
    }
    let height = wrapped.len().max(1) as f32 * LINE_H + 16.0;
    let mut body = col()
        .role("alert")
        .label(lines.join(" "))
        .access(lumen_framework::AccessInfo::default().with_live(lumen_framework::Live::Assertive))
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(mix_alpha(t().destructive, 10.0, 255))
        .border(mix_alpha(t().destructive, 40.0, 255), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 8.0));
    for text in wrapped {
        body = body.child(
            El::text(text, FS_SMALL, red())
                .fit_content()
                .height(Size::Fixed(LINE_H)),
        );
    }
    (body, height)
}
