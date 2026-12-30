//! The terminal cursor.

use super::*;

/// Where and how the cursor is drawn on a row.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct CursorDraw {
    pub(in crate::view) col: u16,
    pub(in crate::view) shape: CursorShape,
    /// The terminal has the keyboard; otherwise the cursor is an outline.
    pub(in crate::view) focused: bool,
}

pub(super) fn cursor_el(
    cells: &[TerminalCell],
    cursor: CursorDraw,
    font_size: f32,
    row_h: f32,
    default_fg: Color,
    family: Option<&str>,
) -> El {
    let adv = cell_width(font_size, family);
    let cell = cells.get(usize::from(cursor.col));
    let cells_wide = f32::from(cell.map_or(1, |cell| cell.width.max(1)));
    let w = adv * cells_wide;
    let x = f32::from(cursor.col) * adv;
    let color = cell.map_or(default_fg, |cell| terminal_cell_colors(cell, default_fg).0);
    let color = if color == crate::theme_tokens::terminal_bg() {
        default_fg
    } else {
        color
    };
    let at = |el: El| el.absolute(x, 1.0);
    match (cursor.shape, cursor.focused) {
        (CursorShape::Block, true) => {
            let mut text = String::new();
            if let Some(cell) = cell {
                cell.push_to(&mut text);
            }
            let mut block = row()
                .size(Size::Fixed(w), Size::Fixed(row_h - 2.0))
                .fill(color)
                .center();
            if !text.trim().is_empty() {
                block = block.child(
                    mono_el(text, font_size, crate::theme_tokens::terminal_bg(), family)
                        .bold()
                        .size(Size::Fixed(w), Size::Fixed(row_h - 2.0)),
                );
            }
            at(block)
        }
        (CursorShape::Underline, true) => rule(x, row_h - 3.0, w, 2.0, color),
        (CursorShape::Beam, true) => rule(x, 1.0, 2.0, row_h - 2.0, color),
        // Unfocused (or HollowBlock): an outline that leaves the glyph readable.
        _ => at(row()
            .size(Size::Fixed(w), Size::Fixed(row_h - 2.0))
            .border(color, 1.0)),
    }
}
