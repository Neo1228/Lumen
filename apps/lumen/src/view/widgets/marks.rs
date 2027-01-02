//! Small painted marks: status dot, worker dock grid and dashed outline.

use crate::view::prelude::*;
use crate::view::theme::{HAIRLINE, RADIUS_XS};

/// A dashed rectangle outline built from absolute 1px/2px edge segments, because the renderer has
/// no dashed border primitive. Marks an empty place that can be filled (empty shortcut state,
/// folder-drop target ring).
pub(in crate::view) fn dashed_outline(
    width: f32,
    height: f32,
    radius: f32,
    thickness: f32,
    color: Color,
) -> El {
    let dash: f32 = if thickness >= 2.0 { 6.0 } else { 4.0 };
    let gap = dash;
    let inset = radius.min(width / 2.0).min(height / 2.0);
    let mut outline = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0);
    let mut x = inset;
    while x + thickness <= width - inset {
        let w = dash.min(width - inset - x);
        outline = outline.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(thickness))
                .absolute(x, 0.0)
                .fill(color),
        );
        outline = outline.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(thickness))
                .absolute(x, height - thickness)
                .fill(color),
        );
        x += dash + gap;
    }
    let mut y = inset;
    while y + thickness <= height - inset {
        let h = dash.min(height - inset - y);
        outline = outline.child(
            row()
                .size(Size::Fixed(thickness), Size::Fixed(h))
                .absolute(0.0, y)
                .fill(color),
        );
        outline = outline.child(
            row()
                .size(Size::Fixed(thickness), Size::Fixed(h))
                .absolute(width - thickness, y)
                .fill(color),
        );
        y += dash + gap;
    }
    outline
}

pub(in crate::view) fn dot(color: Color) -> El {
    row()
        .size(Size::Fixed(6.0), Size::Fixed(6.0))
        .fill(color)
        .radius(RADIUS_XS)
}

/// A cell of the worker dock dot grid : nine 2x2 dots in a 3x3 grid with 1px gaps.
/// Each swings between .3 and .9 opacity in 2 s, offset by 250 ms * (row + col). Reduced motion holds the dots at .9.
pub(in crate::view) fn worker_dock_dot_grid(color: Color) -> El {
    let mut grid = col()
        .size(Size::Fixed(11.0), Size::Fixed(11.0)) // token-ignore: a glyph of nine dots
        .gap(HAIRLINE);
    for row_i in 0..3u32 {
        let mut dot_row = row().size(Size::Grow(1.0), Size::Fixed(3.0)).gap(HAIRLINE); // token-ignore: a row of that glyph
        for col_i in 0..3u32 {
            let delay = 250.0 * f32::from((row_i + col_i) as u16);
            dot_row = dot_row.child(
                row()
                    .size(Size::Fixed(3.0), Size::Fixed(3.0)) // token-ignore: a dot of that glyph
                    .fill(color)
                    .radius(RADIUS_XS)
                    .pulse_wave(delay / 2000.0),
            );
        }
        grid = grid.child(dot_row);
    }
    grid
}
