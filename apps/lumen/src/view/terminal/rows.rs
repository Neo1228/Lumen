//! Terminal grid rows: cell colours, underlines and text runs.

use super::*;
use crate::view::theme::{SPACE_XS, over, wash};

/// Terminal grid text size and row height from the preference (default 12.5px / 19px).
/// Text advances are fractional; drawn carets sit on the half-pixel grid.
pub(super) fn half_px(x: f32) -> f32 {
    (x * 2.0).round() / 2.0
}

pub(super) fn terminal_font(state: &State) -> f32 {
    state.terminal_font_px()
}

/// Named monospace family chosen in Settings (`None`: built-in mono face).
pub(super) fn terminal_family(state: &State) -> Option<&'static str> {
    state.settings_ui().prefs().terminal_font_family()
}

pub(super) fn terminal_row_h(state: &State) -> f32 {
    state.terminal_row_px()
}

/// A monospace label in the terminal's chosen family.
pub(super) fn mono_el(
    text: impl Into<String>,
    size: f32,
    color: Color,
    family: Option<&str>,
) -> El {
    let el = El::mono(text, size, color);
    match family {
        Some(family) => el.font_family(family),
        None => el,
    }
}

/// Space left of the grid inside the card, and above/below it.
pub(super) const GRID_PAD_X: f32 = SPACE_XS;

pub(super) const GRID_PAD_Y: f32 = SPACE_XS;

/// Scrollbar lane at the right edge of the card (`ScrollThumb::Sleek` is 12px).
pub(super) const LANE_W: f32 = 12.0;

/// Width of one terminal cell: the monospace advance of the grid font in its family.
pub(in super::super) fn cell_width(font_size: f32, family: Option<&str>) -> f32 {
    mono_width_family("M", font_size, family)
}

pub(in super::super) fn terminal_cell_color(rgb: (u8, u8, u8)) -> Color {
    Color::rgb(rgb.0, rgb.1, rgb.2)
}

/// Resolved colours of a cell: reverse video swapped in, dimming, selection, search hits and
/// hidden text applied. `bg` is `None` where the card's own background shows.
pub(in super::super) fn terminal_cell_colors(
    cell: &TerminalCell,
    default_fg: Color,
) -> (Color, Option<Color>) {
    let page = crate::theme_tokens::terminal_bg();
    let mut fg = cell.fg.map_or(default_fg, terminal_cell_color);
    let mut bg = cell.bg.map(terminal_cell_color);
    if cell.inverse {
        let inv_fg = bg.unwrap_or(page);
        bg = Some(cell.fg.map_or(default_fg, terminal_cell_color));
        fg = inv_fg;
    }
    if cell.dim {
        fg = over(wash(fg, 153), bg.unwrap_or(page));
    }
    if cell.selected {
        bg = Some(over(selection_fill(), bg.unwrap_or(page)));
    }
    match cell.highlight {
        Highlight::None => {}
        Highlight::Found => {
            bg = Some(over(crate::view::brand::TERMINAL_MATCH, bg.unwrap_or(page)));
        }
        Highlight::Current => {
            bg = Some(over(
                crate::view::brand::TERMINAL_MATCH_ACTIVE,
                bg.unwrap_or(page),
            ));
            fg = crate::view::brand::TERMINAL_MATCH_INK;
        }
    }
    if cell.hidden {
        fg = bg.unwrap_or(page);
    }
    (fg, bg)
}

/// Cells that may share one text label and background rectangle.
pub(super) fn same_run(a: &TerminalCell, b: &TerminalCell, default_fg: Color) -> bool {
    a.bold == b.bold
        && a.italic == b.italic
        && a.strike == b.strike
        && a.underline == b.underline
        && a.underline_color == b.underline_color
        && a.link_hover == b.link_hover
        && terminal_cell_colors(a, default_fg) == terminal_cell_colors(b, default_fg)
}

/// A horizontal line decoration `w` wide at `y`, as one rectangle.
pub(super) fn rule(x: f32, y: f32, w: f32, h: f32, color: Color) -> El {
    row()
        .size(Size::Fixed(w), Size::Fixed(h))
        .fill(color)
        .absolute(x, y)
}

/// Underline of the given style under a run `w` wide starting at `x`.
pub(super) fn underline_el(style: Underline, x: f32, w: f32, row_h: f32, color: Color) -> Vec<El> {
    let base = row_h - 2.5;
    match style {
        Underline::None => Vec::new(),
        Underline::Single => vec![rule(x, base, w, 1.2, color)],
        Underline::Double => vec![
            rule(x, base, w, 1.0, color),
            rule(x, base - 3.0, w, 1.0, color),
        ],
        // Pixel waves: 3px steps alternating one pixel up and down.
        Underline::Curly => (0..(w / 3.0).ceil() as usize)
            .map(|step| {
                let up = step % 2 == 0;
                rule(
                    x + step as f32 * 3.0,
                    base - if up { 1.5 } else { 0.0 },
                    3.0,
                    1.0,
                    color,
                )
            })
            .collect(),
        Underline::Dotted => (0..(w / 2.0).ceil() as usize)
            .map(|step| rule(x + step as f32 * 2.0, base, 1.0, 1.0, color))
            .collect(),
        Underline::Dashed => (0..(w / 6.0).ceil() as usize)
            .map(|step| {
                rule(
                    x + step as f32 * 6.0,
                    base,
                    (w - step as f32 * 6.0).min(4.0),
                    1.0,
                    color,
                )
            })
            .collect(),
    }
}

/// One screen row. Runs of equal style are single labels placed by column, so drift does not
/// accumulate and a wide glyph (CJK, emoji) keeps the columns after it aligned.
pub(in super::super) fn terminal_row_el(
    cells: &[TerminalCell],
    cursor: Option<CursorDraw>,
    font_size: f32,
    row_h: f32,
    max_cols: usize,
    default_fg: Color,
    family: Option<&str>,
) -> El {
    let mut out = row()
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .align(Align::Start)
        .gap(0.0);
    let adv = cell_width(font_size, family);
    let visible = cells.len().min(max_cols);
    let mut col = 0usize;
    // One buffer for every run: a blank run (most of a row) leaves it for the next, a drawn
    // run hands it to its label.
    let mut text = String::new();
    while col < visible {
        let first = &cells[col];
        let (fg, bg) = terminal_cell_colors(first, default_fg);
        let start = col;
        text.clear();
        let mut blank = true;
        while col < visible && (col == start || same_run(first, &cells[col], default_fg)) {
            let cell = &cells[col];
            if cell.width > 0 {
                cell.push_to(&mut text);
                blank &= cell.ch == ' ' && cell.marks.is_none();
            }
            col += 1;
        }
        let width = (col - start) as f32 * adv;
        let x = start as f32 * adv;
        let style = if first.link_hover && first.underline == Underline::None {
            Underline::Single
        } else {
            first.underline
        };
        let decorated = style != Underline::None || first.strike;
        if bg.is_none() && blank && !decorated {
            continue;
        }
        let mut segment = row()
            .size(Size::Fixed(width + 0.6), Size::Fixed(row_h))
            .align(Align::Center)
            .absolute(x, 0.0);
        if let Some(bg) = bg {
            segment = segment.fill(bg);
        }
        if !blank {
            let mut label = mono_el(std::mem::take(&mut text), font_size, fg, family)
                .size(Size::Fixed(width + 0.6), Size::Fixed(row_h));
            if first.bold {
                label = label.bold();
            }
            if first.italic {
                label = label.italic();
            }
            segment = segment.child(label);
        }
        let line_color = first.underline_color.map_or(fg, terminal_cell_color);
        for line in underline_el(style, 0.0, width, row_h, line_color) {
            segment = segment.child(line);
        }
        if first.strike {
            segment = segment.child(rule(0.0, row_h * 0.5, width, 1.0, fg));
        }
        out = out.child(segment);
    }
    if let Some(cursor) = cursor
        && usize::from(cursor.col) < max_cols
    {
        out = out.child(cursor_el(
            cells, cursor, font_size, row_h, default_fg, family,
        ));
    }
    out
}
