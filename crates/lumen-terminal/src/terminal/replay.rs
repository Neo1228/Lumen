//! Screen replay for a terminal daemon: the bytes that rebuild the current screen, its history
//! and the program's input modes in a fresh emulator, and the output tap that follows them.
//!
//! The dump and the tap are installed under the emulator lock. The reader thread feeds the
//! emulator and picks the tap for those bytes under that lock too, then sends them after it, so a
//! client sees the replay first and every later byte exactly once.

#[cfg(any(unix, windows))]
use std::sync::atomic::Ordering;
#[cfg(any(unix, windows))]
use std::sync::mpsc::SyncSender;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::{Color, NamedColor};

use super::emulator::Emulator;
#[cfg(any(unix, windows))]
use super::{TerminalSession, lock};

/// Base ANSI slot (`0..=7`) of a named colour, dim variants included.
const fn base_slot(named: NamedColor) -> Option<u8> {
    Some(match named {
        NamedColor::Black | NamedColor::DimBlack => 0,
        NamedColor::Red | NamedColor::DimRed => 1,
        NamedColor::Green | NamedColor::DimGreen => 2,
        NamedColor::Yellow | NamedColor::DimYellow => 3,
        NamedColor::Blue | NamedColor::DimBlue => 4,
        NamedColor::Magenta | NamedColor::DimMagenta => 5,
        NamedColor::Cyan | NamedColor::DimCyan => 6,
        NamedColor::White | NamedColor::DimWhite => 7,
        _ => return None,
    })
}

const fn bright_slot(named: NamedColor) -> Option<u8> {
    Some(match named {
        NamedColor::BrightBlack => 0,
        NamedColor::BrightRed => 1,
        NamedColor::BrightGreen => 2,
        NamedColor::BrightYellow => 3,
        NamedColor::BrightBlue => 4,
        NamedColor::BrightMagenta => 5,
        NamedColor::BrightCyan => 6,
        NamedColor::BrightWhite => 7,
        _ => return None,
    })
}

/// SGR parameters selecting `color` as foreground (`fg`) or background; empty for the default.
fn color_params(color: Color, fg: bool, out: &mut String) {
    let (base, bright, extended) = if fg { (30, 90, 38) } else { (40, 100, 48) };
    match color {
        Color::Named(named) => {
            if let Some(slot) = base_slot(named) {
                out.push_str(&format!(";{}", base + slot));
            } else if let Some(slot) = bright_slot(named) {
                out.push_str(&format!(";{}", bright + slot));
            }
        }
        Color::Indexed(index) => out.push_str(&format!(";{extended};5;{index}")),
        Color::Spec(rgb) => out.push_str(&format!(";{extended};2;{};{};{}", rgb.r, rgb.g, rgb.b)),
    }
}

/// The SGR sequence that sets exactly the attributes of `cell` (starting from a reset).
fn sgr(cell: &Cell) -> String {
    let mut params = String::from("0");
    let flags = cell.flags;
    for (flag, code) in [
        (Flags::BOLD, "1"),
        (Flags::DIM, "2"),
        (Flags::ITALIC, "3"),
        (Flags::INVERSE, "7"),
        (Flags::HIDDEN, "8"),
        (Flags::STRIKEOUT, "9"),
    ] {
        if flags.contains(flag) {
            params.push(';');
            params.push_str(code);
        }
    }
    if flags.contains(Flags::UNDERCURL) {
        params.push_str(";4:3");
    } else if flags.contains(Flags::DOUBLE_UNDERLINE) {
        params.push_str(";4:2");
    } else if flags.contains(Flags::DOTTED_UNDERLINE) {
        params.push_str(";4:4");
    } else if flags.contains(Flags::DASHED_UNDERLINE) {
        params.push_str(";4:5");
    } else if flags.contains(Flags::UNDERLINE) {
        params.push_str(";4");
    }
    color_params(cell.fg, true, &mut params);
    color_params(cell.bg, false, &mut params);
    format!("\x1b[{params}m")
}

fn is_blank(cell: &Cell) -> bool {
    cell.c == ' '
        && cell.bg == Color::Named(NamedColor::Background)
        && cell.flags.is_empty()
        && cell.zerowidth().is_none()
}

fn is_spacer(cell: &Cell) -> bool {
    cell.flags
        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
}

/// Append the text of grid line `line` with its colours; trailing default cells are dropped.
fn push_line(emu: &Emulator, line: i32, out: &mut Vec<u8>) {
    let row = &emu.term.grid()[Line(line)];
    let columns = emu.term.columns();
    let end = (0..columns)
        .rev()
        .find(|col| !is_blank(&row[Column(*col)]))
        .map_or(0, |col| col + 1);
    let mut pen = String::new();
    let mut text = String::new();
    for col in 0..end {
        let cell = &row[Column(col)];
        if is_spacer(cell) {
            continue;
        }
        let wanted = sgr(cell);
        if wanted != pen {
            out.extend_from_slice(text.as_bytes());
            text.clear();
            out.extend_from_slice(wanted.as_bytes());
            pen = wanted;
        }
        text.push(if cell.c < ' ' { ' ' } else { cell.c });
        for mark in cell.zerowidth().into_iter().flatten() {
            text.push(*mark);
        }
    }
    out.extend_from_slice(text.as_bytes());
    out.extend_from_slice(b"\x1b[0m");
}

/// Bytes that make a fresh emulator of the same size show what `emu` shows now.
///
/// History comes first as ordinary lines so it scrolls into the new emulator's scrollback; the
/// alternate screen is repainted without the main screen behind it.
pub(super) fn replay_bytes(emu: &Emulator) -> Vec<u8> {
    let term = &emu.term;
    let mode = *term.mode();
    let mut out: Vec<u8> = Vec::with_capacity(16 * 1024);
    out.extend_from_slice(b"\x1b[0m\x1b[?25l");
    if mode.contains(TermMode::ALT_SCREEN) {
        out.extend_from_slice(b"\x1b[?1049h\x1b[2J");
    }
    let first = term.topmost_line().0;
    let last = i32::try_from(term.screen_lines()).unwrap_or(i32::MAX) - 1;
    for line in first..=last {
        push_line(emu, line, &mut out);
        if line < last {
            out.extend_from_slice(b"\r\n");
        }
    }
    let cursor = term.grid().cursor.point;
    out.extend_from_slice(
        format!("\x1b[{};{}H", cursor.line.0 + 1, cursor.column.0 + 1).as_bytes(),
    );
    for (flag, on) in [
        (TermMode::APP_CURSOR, "\x1b[?1h"),
        (TermMode::APP_KEYPAD, "\x1b="),
        (TermMode::BRACKETED_PASTE, "\x1b[?2004h"),
        (TermMode::MOUSE_REPORT_CLICK, "\x1b[?1000h"),
        (TermMode::MOUSE_DRAG, "\x1b[?1002h"),
        (TermMode::MOUSE_MOTION, "\x1b[?1003h"),
        (TermMode::FOCUS_IN_OUT, "\x1b[?1004h"),
        (TermMode::UTF8_MOUSE, "\x1b[?1005h"),
        (TermMode::SGR_MOUSE, "\x1b[?1006h"),
        (TermMode::ALTERNATE_SCROLL, "\x1b[?1007h"),
    ] {
        if mode.contains(flag) {
            out.extend_from_slice(on.as_bytes());
        }
    }
    if !mode.contains(TermMode::LINE_WRAP) {
        out.extend_from_slice(b"\x1b[?7l");
    }
    let kitty: u32 = [
        (TermMode::DISAMBIGUATE_ESC_CODES, 1),
        (TermMode::REPORT_EVENT_TYPES, 2),
        (TermMode::REPORT_ALTERNATE_KEYS, 4),
        (TermMode::REPORT_ALL_KEYS_AS_ESC, 8),
        (TermMode::REPORT_ASSOCIATED_TEXT, 16),
    ]
    .iter()
    .filter(|(flag, _)| mode.contains(*flag))
    .map(|(_, bit)| bit)
    .sum();
    if kitty != 0 {
        out.extend_from_slice(format!("\x1b[>{kitty}u").as_bytes());
    }
    if mode.contains(TermMode::SHOW_CURSOR) {
        out.extend_from_slice(b"\x1b[?25h");
    }
    out
}

#[cfg(any(unix, windows))]
impl TerminalSession {
    /// Start forwarding every byte the program prints to `tap` and return the replay of the
    /// screen as it is at that instant. Replaces an earlier tap.
    pub(crate) fn attach_tap(&self, tap: SyncSender<Vec<u8>>) -> Vec<u8> {
        let emu = self.shared.emu.lock();
        let replay = replay_bytes(&emu);
        *lock(&self.shared.tap) = Some(tap);
        replay
    }

    /// The reader saw end of file: every byte of output has been sent to the tap.
    pub(crate) fn output_ended(&self) -> bool {
        self.shared.eof.load(Ordering::Acquire)
    }

    /// Stop forwarding output.
    pub(crate) fn detach_tap(&self) {
        *lock(&self.shared.tap) = None;
    }
}
