//! Rendered terminal cells: grid cells resolved to RGB with their text decorations.

use std::sync::Arc;

use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

use super::palette::TerminalColors;

/// `(red, green, blue)`.
pub type Rgb8 = (u8, u8, u8);

/// Line drawn under a cell's text (`SGR 4`, `4:2`, `4:3`, `4:4`, `4:5`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// How a cell relates to the search results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Highlight {
    #[default]
    None,
    /// Part of a search hit.
    Found,
    /// Part of the hit the search bar is on.
    Current,
}

/// A single rendered terminal cell with resolved RGB colors and text flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalCell {
    /// Base character (`' '` for an empty cell).
    pub ch: char,
    /// Combining marks and joiners stacked on `ch` (rare, so boxed).
    pub marks: Option<Box<str>>,
    pub fg: Option<Rgb8>,
    pub bg: Option<Rgb8>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: Underline,
    pub underline_color: Option<Rgb8>,
    pub strike: bool,
    pub inverse: bool,
    /// `SGR 8`: the text is invisible (the background still paints).
    pub hidden: bool,
    /// Columns the glyph covers: `2` for a wide character, `0` for the cell its right half
    /// occupies (draw nothing there), `1` otherwise.
    pub width: u8,
    /// The OSC 8 hyperlink target this cell belongs to.
    pub link: Option<Arc<str>>,
    pub selected: bool,
    pub highlight: Highlight,
    /// The pointer is over a link containing this cell: draw it underlined.
    pub link_hover: bool,
}

impl Default for TerminalCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            marks: None,
            fg: None,
            bg: None,
            bold: false,
            dim: false,
            italic: false,
            underline: Underline::None,
            underline_color: None,
            strike: false,
            inverse: false,
            hidden: false,
            width: 1,
            link: None,
            selected: false,
            highlight: Highlight::None,
            link_hover: false,
        }
    }
}

impl TerminalCell {
    /// Append this cell's text (base character and marks) to `out`.
    pub fn push_to(&self, out: &mut String) {
        out.push(self.ch);
        if let Some(marks) = &self.marks {
            out.push_str(marks);
        }
    }
}

/// Terminal columns `text` covers (wide characters take two, combining marks none).
pub fn text_cells(text: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(text)
}

/// Standard xterm 16-color palette.
const ANSI_PALETTE: [Rgb8; 16] = [
    (0x00, 0x00, 0x00),
    (0xcc, 0x66, 0x66),
    (0xb5, 0xbd, 0x68),
    (0xf0, 0xc6, 0x74),
    (0x81, 0xa2, 0xbe),
    (0xb2, 0x94, 0xbb),
    (0x8a, 0xbe, 0xb7),
    (0xc5, 0xc8, 0xc6),
    (0x66, 0x66, 0x66),
    (0xff, 0x33, 0x34),
    (0xb9, 0xca, 0x4a),
    (0xe7, 0xc5, 0x47),
    (0x7a, 0xa6, 0xda),
    (0xc3, 0x97, 0xd8),
    (0x70, 0xc0, 0xb1),
    (0xea, 0xea, 0xea),
];

/// Default RGB of palette entry `idx` (`0..=255`): the 16 ANSI colors, the 6x6x6 cube, the
/// grayscale ramp.
pub fn indexed_rgb(idx: u8) -> Rgb8 {
    if idx < 16 {
        ANSI_PALETTE[usize::from(idx)]
    } else if idx < 232 {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let idx = idx - 16;
        (
            LEVELS[usize::from(idx / 36)],
            LEVELS[usize::from((idx / 6) % 6)],
            LEVELS[usize::from(idx % 6)],
        )
    } else {
        let level = 8 + (idx - 232) * 10;
        (level, level, level)
    }
}

/// What the terminal paints by default, answered to OSC 10/11 colour queries (vim and others
/// pick a light or dark scheme from it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultColors {
    pub foreground: Rgb8,
    pub background: Rgb8,
}

impl DefaultColors {
    pub const DARK: Self = Self {
        foreground: (0xff, 0xff, 0xff),
        background: (0x28, 0x2c, 0x34),
    };
    pub const LIGHT: Self = Self {
        foreground: (0x2e, 0x34, 0x34),
        background: (0xff, 0xff, 0xff),
    };
}

/// Palette slot of a named colour (`0..=15` ANSI, `256..` special).
fn named_slot(named: NamedColor) -> usize {
    named as usize
}

/// RGB for palette `slot` honouring OSC 4/10/11 overrides, `None` for the terminal defaults.
fn slot_rgb(slot: usize, colors: &Colors, palette: TerminalColors) -> Option<Rgb8> {
    if let Some(Rgb { r, g, b }) = colors[slot] {
        return Some((r, g, b));
    }
    if slot < 16 {
        return Some(palette.ansi[slot]);
    }
    u8::try_from(slot).ok().map(indexed_rgb)
}

/// Resolve a grid colour with the default palette. The default foreground/background (and
/// cursor) map to `None` so the view paints its theme colours.
#[cfg(test)]
pub(super) fn resolve_color(color: Color, colors: &Colors) -> Option<Rgb8> {
    resolve_color_with(color, colors, TerminalColors::default())
}

/// Resolve a grid colour. The default foreground/background (and cursor) map to `None` so the
/// view paints its theme colours; indexed colours below 16 follow the chosen palette unless
/// the program overrode them with OSC 4.
pub(super) fn resolve_color_with(
    color: Color,
    colors: &Colors,
    palette: TerminalColors,
) -> Option<Rgb8> {
    match color {
        Color::Spec(Rgb { r, g, b }) => Some((r, g, b)),
        Color::Indexed(idx) => slot_rgb(usize::from(idx), colors, palette),
        Color::Named(named) => {
            let base = match named {
                NamedColor::Foreground
                | NamedColor::Background
                | NamedColor::Cursor
                | NamedColor::BrightForeground
                | NamedColor::DimForeground => {
                    return colors[named_slot(named)].map(|Rgb { r, g, b }| (r, g, b));
                }
                NamedColor::DimBlack => NamedColor::Black,
                NamedColor::DimRed => NamedColor::Red,
                NamedColor::DimGreen => NamedColor::Green,
                NamedColor::DimYellow => NamedColor::Yellow,
                NamedColor::DimBlue => NamedColor::Blue,
                NamedColor::DimMagenta => NamedColor::Magenta,
                NamedColor::DimCyan => NamedColor::Cyan,
                NamedColor::DimWhite => NamedColor::White,
                other => other,
            };
            slot_rgb(named_slot(base), colors, palette)
        }
    }
}

fn underline_of(flags: Flags) -> Underline {
    if flags.contains(Flags::UNDERCURL) {
        Underline::Curly
    } else if flags.contains(Flags::DOUBLE_UNDERLINE) {
        Underline::Double
    } else if flags.contains(Flags::DOTTED_UNDERLINE) {
        Underline::Dotted
    } else if flags.contains(Flags::DASHED_UNDERLINE) {
        Underline::Dashed
    } else if flags.contains(Flags::UNDERLINE) {
        Underline::Single
    } else {
        Underline::None
    }
}

/// The cell as the view draws it under `palette`. Selection, search and hover state are added
/// by the caller.
pub(super) fn terminal_cell_from(
    cell: &Cell,
    colors: &Colors,
    palette: TerminalColors,
) -> TerminalCell {
    let flags = cell.flags;
    let dim_named = matches!(
        cell.fg,
        Color::Named(
            NamedColor::DimBlack
                | NamedColor::DimRed
                | NamedColor::DimGreen
                | NamedColor::DimYellow
                | NamedColor::DimBlue
                | NamedColor::DimMagenta
                | NamedColor::DimCyan
                | NamedColor::DimWhite
                | NamedColor::DimForeground
        )
    );
    let width = if flags.contains(Flags::WIDE_CHAR) {
        2
    } else if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
        0
    } else {
        1
    };
    let marks = cell
        .zerowidth()
        .filter(|marks| !marks.is_empty())
        .map(|marks| marks.iter().collect::<String>().into_boxed_str());
    TerminalCell {
        // Tabs and stray controls occupy a cell but draw nothing.
        ch: if width == 0 || cell.c.is_control() {
            ' '
        } else {
            cell.c
        },
        marks,
        fg: resolve_color_with(cell.fg, colors, palette),
        bg: resolve_color_with(cell.bg, colors, palette),
        bold: flags.contains(Flags::BOLD),
        dim: flags.contains(Flags::DIM) || dim_named,
        italic: flags.contains(Flags::ITALIC),
        underline: underline_of(flags),
        underline_color: cell
            .underline_color()
            .and_then(|color| resolve_color_with(color, colors, palette)),
        strike: flags.contains(Flags::STRIKEOUT),
        inverse: flags.contains(Flags::INVERSE),
        hidden: flags.contains(Flags::HIDDEN),
        width,
        link: cell
            .extra
            .is_some()
            .then(|| cell.hyperlink())
            .flatten()
            .map(|link| Arc::from(link.uri())),
        selected: false,
        highlight: Highlight::None,
        link_hover: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_palette_covers_ansi_cube_and_ramp() {
        assert_eq!(indexed_rgb(0), (0x00, 0x00, 0x00));
        assert_eq!(indexed_rgb(1), (0xcc, 0x66, 0x66));
        assert_eq!(indexed_rgb(7), (0xc5, 0xc8, 0xc6));
        assert_eq!(indexed_rgb(9), (0xff, 0x33, 0x34));
        assert_eq!(indexed_rgb(15), (0xea, 0xea, 0xea));
        // 16 + 36*r + 6*g + b
        assert_eq!(indexed_rgb(16), (0, 0, 0));
        assert_eq!(indexed_rgb(196), (0xff, 0, 0));
        assert_eq!(indexed_rgb(231), (0xff, 0xff, 0xff));
        assert_eq!(indexed_rgb(232), (8, 8, 8));
        assert_eq!(indexed_rgb(255), (238, 238, 238));
    }

    #[test]
    fn default_colors_resolve_to_none_and_osc_overrides_win() {
        let mut colors = Colors::default();
        assert_eq!(
            resolve_color(Color::Named(NamedColor::Foreground), &colors),
            None
        );
        assert_eq!(
            resolve_color(Color::Named(NamedColor::Red), &colors),
            Some((0xcc, 0x66, 0x66))
        );
        assert_eq!(
            resolve_color(Color::Named(NamedColor::DimRed), &colors),
            Some((0xcc, 0x66, 0x66)),
            "dim colours use the base hue; the cell carries the dim flag"
        );
        colors[1] = Some(Rgb { r: 1, g: 2, b: 3 });
        assert_eq!(
            resolve_color(Color::Indexed(1), &colors),
            Some((1, 2, 3)),
            "OSC 4 recolours a palette slot"
        );
        assert_eq!(
            resolve_color(Color::Spec(Rgb { r: 9, g: 8, b: 7 }), &colors),
            Some((9, 8, 7))
        );
    }
}
