//! Which rows of a list with uneven heights a scrolled view shows.

use std::ops::Range;

/// The rows, of `count` that start at `offsets`, that intersect `[top, bottom)`.
pub(crate) fn rows_between(offsets: &[f32], count: usize, top: f32, bottom: f32) -> Range<usize> {
    if count == 0 {
        return 0..0;
    }
    let first = offsets.partition_point(|&y| y <= top).saturating_sub(1);
    let last = offsets.partition_point(|&y| y < bottom);
    first.min(count)..last.min(count)
}
