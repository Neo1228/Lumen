//! Rendered terminal cells: grid cells resolved to RGB with their text decorations.

use std::sync::{Arc, LazyLock};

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

/// How cells are coloured beyond the palette: the "bold text in bright colors" and minimum
/// contrast preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RenderOptions {
    /// Draw bold text in the bright variant of the eight base ANSI colours.
    pub bold_bright: bool,
    /// Smallest foreground/background contrast ratio to keep (`0.0` leaves colours alone).
    pub min_contrast: f32,
}

/// The bright variant of a base ANSI colour (SGR 30-37 or indexed 0-7); others stay.
fn brighten(color: Color) -> Color {
    match color {
        Color::Named(named) => Color::Named(match named {
            NamedColor::Black => NamedColor::BrightBlack,
            NamedColor::Red => NamedColor::BrightRed,
            NamedColor::Green => NamedColor::BrightGreen,
            NamedColor::Yellow => NamedColor::BrightYellow,
            NamedColor::Blue => NamedColor::BrightBlue,
            NamedColor::Magenta => NamedColor::BrightMagenta,
            NamedColor::Cyan => NamedColor::BrightCyan,
            NamedColor::White => NamedColor::BrightWhite,
            other => other,
        }),
        Color::Indexed(index) if index < 8 => Color::Indexed(index + 8),
        other => other,
    }
}

/// An sRGB channel in linear light. A table of the 256 values: a minimum contrast reads six
/// channels or more per cell, and a `powf` for each made a full redraw many times slower.
fn channel_luminance(value: u8) -> f32 {
    static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|value| {
            let c = value as f32 / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    LINEAR[usize::from(value)]
}

fn luminance(rgb: Rgb8) -> f32 {
    0.2126 * channel_luminance(rgb.0)
        + 0.7152 * channel_luminance(rgb.1)
        + 0.0722 * channel_luminance(rgb.2)
}

fn contrast_ratio(a: Rgb8, b: Rgb8) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `fg` moved toward white (dark background) or black (light background) until it reaches
/// `min` contrast against `bg`, or as far as it can go.
fn with_min_contrast(fg: Rgb8, bg: Rgb8, min: f32) -> Rgb8 {
    if contrast_ratio(fg, bg) >= min {
        return fg;
    }
    let target: u8 = if luminance(bg) < 0.5 { 255 } else { 0 };
    let mix = |from: u8, t: f32| -> u8 {
        let value = f32::from(from) + (f32::from(target) - f32::from(from)) * t;
        value.round().clamp(0.0, 255.0) as u8
    };
    let mut out = fg;
    for step in 1..=20 {
        let t = step as f32 / 20.0;
        out = (mix(fg.0, t), mix(fg.1, t), mix(fg.2, t));
        if contrast_ratio(out, bg) >= min {
            break;
        }
    }
    out
}

/// The cell as the view draws it under `palette`. Selection, search and hover state are added
/// by the caller.
pub(super) fn terminal_cell_from(
    cell: &Cell,
    colors: &Colors,
    palette: TerminalColors,
    options: RenderOptions,
) -> TerminalCell {
    let flags = cell.flags;
    let fg_color = if options.bold_bright && flags.contains(Flags::BOLD) {
        brighten(cell.fg)
    } else {
        cell.fg
    };
    let mut fg = resolve_color_with(fg_color, colors, palette);
    let bg = resolve_color_with(cell.bg, colors, palette);
    if options.min_contrast > 0.0 && !flags.intersects(Flags::INVERSE | Flags::HIDDEN) {
        let shown = fg.unwrap_or(palette.foreground);
        let adjusted = with_min_contrast(
            shown,
            bg.unwrap_or(palette.background),
            options.min_contrast,
        );
        if adjusted != shown {
            fg = Some(adjusted);
        }
    }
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
        fg,
        bg,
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
