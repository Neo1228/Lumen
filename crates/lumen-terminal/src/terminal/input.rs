//! What the UI sends to the program: key, paste and mouse byte sequences.
//!
//! Pure functions over [`InputModes`] (the DECSET state the program asked for). The encodings
//! follow xterm's `ctlseqs` (cursor keys, modifyOtherKeys off, `CSI 1 ; <mods> X` for modified
//! cursor/function keys, SGR 1006 and the legacy X10/UTF-8 mouse formats) and what
//! alacritty/wezterm send for the same input.

use alacritty_terminal::term::TermMode;

/// Modes of the running program that change what the UI must send.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputModes {
    /// DECCKM: cursor keys send `SS3` instead of `CSI`.
    pub app_cursor: bool,
    /// DECSET 2004.
    pub bracketed_paste: bool,
    pub mouse: MouseMode,
    pub mouse_encoding: MouseEncoding,
    /// DECSET 1004: send `CSI I` / `CSI O` when the terminal gains or loses focus.
    pub focus_events: bool,
    /// The alternate screen is active (vim, less, top).
    pub alt_screen: bool,
    /// DECSET 1007: the wheel sends arrow keys on the alternate screen when the program does
    /// not report the mouse.
    pub alt_scroll: bool,
    /// Kitty keyboard protocol flag 1: disambiguate escape codes (CSI u).
    pub kitty_disambiguate: bool,
    /// Kitty keyboard protocol flag 2: report press/release/repeat event types.
    pub kitty_report_events: bool,
    /// Kitty keyboard protocol flag 8: report alternate key codes.
    pub kitty_report_alternate: bool,
    /// Kitty keyboard protocol flag 8 (all keys as CSI u).
    pub kitty_report_all: bool,
    /// Kitty keyboard protocol flag 16: report associated text.
    pub kitty_report_text: bool,
}

/// How much of the mouse the program wants (DECSET 1000 / 1002 / 1003).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum MouseMode {
    #[default]
    Off,
    /// Press and release.
    Click,
    /// Press, release and motion while a button is held.
    Drag,
    /// Everything, including motion with no button.
    Motion,
}

/// Coordinate format of mouse reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseEncoding {
    /// `CSI M` + three bytes; columns/rows past 222 cannot be reported.
    #[default]
    Legacy,
    /// DECSET 1005: like legacy with UTF-8 coordinates (up to 2015).
    Utf8,
    /// DECSET 1006: `CSI < b ; x ; y M|m`.
    Sgr,
}

impl InputModes {
    pub(super) fn from_term(mode: TermMode) -> Self {
        let mouse = if mode.contains(TermMode::MOUSE_MOTION) {
            MouseMode::Motion
        } else if mode.contains(TermMode::MOUSE_DRAG) {
            MouseMode::Drag
        } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
            MouseMode::Click
        } else {
            MouseMode::Off
        };
        let mouse_encoding = if mode.contains(TermMode::SGR_MOUSE) {
            MouseEncoding::Sgr
        } else if mode.contains(TermMode::UTF8_MOUSE) {
            MouseEncoding::Utf8
        } else {
            MouseEncoding::Legacy
        };
        Self {
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            mouse,
            mouse_encoding,
            focus_events: mode.contains(TermMode::FOCUS_IN_OUT),
            alt_screen: mode.contains(TermMode::ALT_SCREEN),
            alt_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
            kitty_disambiguate: mode.contains(TermMode::DISAMBIGUATE_ESC_CODES),
            kitty_report_events: mode.contains(TermMode::REPORT_EVENT_TYPES),
            kitty_report_alternate: mode.contains(TermMode::REPORT_ALTERNATE_KEYS),
            kitty_report_all: mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC),
            kitty_report_text: mode.contains(TermMode::REPORT_ASSOCIATED_TEXT),
        }
    }

    /// Any Kitty keyboard protocol flag the program asked for.
    pub fn kitty_active(&self) -> bool {
        self.kitty_disambiguate
            || self.kitty_report_events
            || self.kitty_report_alternate
            || self.kitty_report_all
            || self.kitty_report_text
    }

    /// The program reports the mouse itself (plain drags then no longer select text).
    pub fn reports_mouse(&self) -> bool {
        self.mouse != MouseMode::Off
    }
}

/// Modifier keys held with a key or mouse event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Mods {
    pub const NONE: Self = Self {
        shift: false,
        alt: false,
        ctrl: false,
    };

    fn is_none(self) -> bool {
        self == Self::NONE
    }

    /// xterm's modifier parameter: `1 + shift + 2 alt + 4 ctrl`.
    fn param(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }
}

/// A non-text key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedKey {
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// `F1`..=`F20`.
    F(u8),
}

/// A key press for [`encode_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Named(NamedKey),
}

/// The byte a Ctrl+`ch` chord produces, as xterm does (`^@` .. `^_`, `^?`).
const fn control_byte(ch: char) -> Option<u8> {
    Some(match ch {
        'a'..='z' => ch as u8 - b'a' + 1,
        'A'..='Z' => ch as u8 - b'A' + 1,
        ' ' | '@' | '2' | '`' => 0x00,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '7' | '/' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

/// `ESC [ <number> ~` or, with modifiers, `ESC [ <number> ; <mods> ~`.
fn tilde(number: u8, mods: Mods) -> Vec<u8> {
    if mods.is_none() {
        format!("\x1b[{number}~").into_bytes()
    } else {
        format!("\x1b[{number};{}~", mods.param()).into_bytes()
    }
}

/// A cursor-style key: `ESC O X` in application mode, `ESC [ X` otherwise, `ESC [ 1 ; <mods> X`
/// when modified.
fn cursor_key(final_byte: char, mods: Mods, application: bool) -> Vec<u8> {
    if !mods.is_none() {
        format!("\x1b[1;{}{final_byte}", mods.param()).into_bytes()
    } else if application {
        format!("\x1bO{final_byte}").into_bytes()
    } else {
        format!("\x1b[{final_byte}").into_bytes()
    }
}

/// Kitty functional key code points for non-character keys.
fn kitty_functional_code(named: NamedKey) -> Option<u32> {
    Some(match named {
        NamedKey::Escape => 27,
        NamedKey::Enter => 13,
        NamedKey::Tab => 9,
        NamedKey::Backspace => 127,
        NamedKey::Insert => 57348,
        NamedKey::Delete => 57349,
        NamedKey::Left => 57350,
        NamedKey::Right => 57351,
        NamedKey::Up => 57352,
        NamedKey::Down => 57353,
        NamedKey::PageUp => 57354,
        NamedKey::PageDown => 57355,
        NamedKey::Home => 57356,
        NamedKey::End => 57357,
        NamedKey::F(n) if (1..=35).contains(&n) => 57363 + u32::from(n),
        NamedKey::F(_) => return None,
    })
}

/// CSI u encoding: `ESC [ code ; mods[:event] u` (the modifier parameter is omitted for 1).
fn kitty_key(code: u32, mods: Mods, modes: &InputModes) -> Vec<u8> {
    let param = mods.param();
    if modes.kitty_report_events {
        format!("\x1b[{code};{param}:1u").into_bytes()
    } else if param == 1 {
        format!("\x1b[{code}u").into_bytes()
    } else {
        format!("\x1b[{code};{param}u").into_bytes()
    }
}

/// Whether and how a key is encoded with the Kitty keyboard protocol.
fn kitty_encoding(key: Key, mods: Mods, modes: &InputModes) -> Option<Vec<u8>> {
    if !modes.kitty_active() {
        return None;
    }
    let unmodified = mods.is_none();
    let emit = modes.kitty_report_all
        || !unmodified
        || (modes.kitty_disambiguate && matches!(key, Key::Named(NamedKey::Escape)));
    if !emit {
        return None;
    }
    match key {
        Key::Char(ch) => {
            let code = if modes.kitty_report_alternate && mods.shift {
                ch as u32
            } else {
                ch.to_lowercase().next().unwrap_or(ch) as u32
            };
            Some(kitty_key(code, mods, modes))
        }
        Key::Named(named) => {
            let code = kitty_functional_code(named)?;
            Some(kitty_key(code, mods, modes))
        }
    }
}

/// Bytes the program reads for `key` with `mods`. Empty for a key with no encoding.
pub fn encode_key(key: Key, mods: Mods, modes: &InputModes) -> Vec<u8> {
    if let Some(bytes) = kitty_encoding(key, mods, modes) {
        return bytes;
    }
    let meta = |mut bytes: Vec<u8>| {
        if mods.alt {
            bytes.insert(0, 0x1b);
        }
        bytes
    };
    match key {
        Key::Char(ch) => {
            if mods.ctrl
                && let Some(byte) = control_byte(ch)
            {
                return meta(vec![byte]);
            }
            let mut buffer = [0u8; 4];
            meta(ch.encode_utf8(&mut buffer).as_bytes().to_vec())
        }
        Key::Named(named) => match named {
            NamedKey::Enter if mods.shift && !mods.alt => b"\n".to_vec(),
            NamedKey::Enter => meta(b"\r".to_vec()),
            NamedKey::Tab if mods.shift => {
                if mods.alt {
                    b"\x1b\x1b[Z".to_vec()
                } else {
                    b"\x1b[Z".to_vec()
                }
            }
            NamedKey::Tab => meta(b"\t".to_vec()),
            NamedKey::Backspace if mods.ctrl && !mods.alt => vec![0x08],
            NamedKey::Backspace => meta(vec![0x7f]),
            NamedKey::Escape => meta(vec![0x1b]),
            NamedKey::Up => cursor_key('A', mods, modes.app_cursor),
            NamedKey::Down => cursor_key('B', mods, modes.app_cursor),
            NamedKey::Right => cursor_key('C', mods, modes.app_cursor),
            NamedKey::Left => cursor_key('D', mods, modes.app_cursor),
            NamedKey::Home => cursor_key('H', mods, modes.app_cursor),
            NamedKey::End => cursor_key('F', mods, modes.app_cursor),
            NamedKey::Insert => tilde(2, mods),
            NamedKey::Delete => tilde(3, mods),
            NamedKey::PageUp => tilde(5, mods),
            NamedKey::PageDown => tilde(6, mods),
            NamedKey::F(n @ 1..=4) => {
                let final_byte = char::from(b'O' + n);
                if mods.is_none() {
                    format!("\x1bO{final_byte}").into_bytes()
                } else {
                    format!("\x1b[1;{}{final_byte}", mods.param()).into_bytes()
                }
            }
            NamedKey::F(n @ 5..=12) => {
                const NUMBERS: [u8; 8] = [15, 17, 18, 19, 20, 21, 23, 24];
                tilde(NUMBERS[usize::from(n - 5)], mods)
            }
            NamedKey::F(n @ 13..=20) => {
                const NUMBERS: [u8; 8] = [25, 26, 28, 29, 31, 32, 33, 34];
                tilde(NUMBERS[usize::from(n - 13)], mods)
            }
            NamedKey::F(_) => Vec::new(),
        },
    }
}

/// Printable-or-whitespace text safe to hand a program: C0 controls other than tab, CR and LF,
/// DEL and the C1 range are dropped. A pasted `ESC [ 201 ~` would otherwise end a bracketed
/// paste early and run the rest as typed commands (the classic paste-injection attack).
pub fn sanitize_paste(text: &str) -> String {
    text.chars()
        .filter(|&ch| matches!(ch, '\t' | '\n' | '\r') || !(ch.is_control()))
        .collect()
}

/// Bytes for pasted `text`. Bracketed paste wraps it in `ESC [ 200 ~` .. `ESC [ 201 ~` and keeps
/// line breaks; otherwise line breaks become `CR`, which is what Enter sends.
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    let clean = sanitize_paste(text);
    if bracketed {
        let mut out = Vec::with_capacity(clean.len() + 12);
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(clean.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        clean.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

/// `path` as one shell word, for typing a dropped file's path at a prompt. Plain paths stay
/// as they are, others are single-quoted, and a path with control characters becomes an
/// ANSI-C string (`$'...'`) so it can never type a line break or an escape.
pub fn quote_path(path: &str) -> String {
    let plain = |ch: char| ch.is_ascii_alphanumeric() || "_-./:@%+=,~".contains(ch);
    if !path.is_empty() && path.chars().all(plain) {
        return path.to_owned();
    }
    if !path.chars().any(char::is_control) {
        return format!("'{}'", path.replace('\'', "'\\''"));
    }
    let mut out = String::from("$'");
    for ch in path.chars() {
        match ch {
            '\\' | '\'' => {
                out.push('\\');
                out.push(ch);
            }
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            ch if ch.is_control() => out.push_str(&format!("\\x{:02x}", u32::from(ch))),
            ch => out.push(ch),
        }
    }
    out.push('\'');
    out
}

/// Which button a [`MouseEvent`] concerns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    /// Motion with no button held.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

/// A pointer event over the terminal grid; `row` and `col` are 0-based cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseEvent {
    pub button: MouseButton,
    pub action: MouseAction,
    pub row: u16,
    pub col: u16,
    pub mods: Mods,
}

/// The report for `event`, or `None` when the program did not ask for it (or the coordinates do
/// not fit the legacy format).
pub fn encode_mouse(event: MouseEvent, modes: &InputModes) -> Option<Vec<u8>> {
    let wheel = matches!(event.button, MouseButton::WheelUp | MouseButton::WheelDown);
    match (event.action, modes.mouse) {
        (_, MouseMode::Off) => return None,
        (MouseAction::Motion, MouseMode::Click) => return None,
        (MouseAction::Motion, MouseMode::Drag) if event.button == MouseButton::None => return None,
        (MouseAction::Release, _) if wheel => return None,
        (MouseAction::Motion, _) if wheel => return None,
        _ => {}
    }
    let mut code: u16 = match event.button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::None => 3,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
    };
    if event.action == MouseAction::Release && modes.mouse_encoding != MouseEncoding::Sgr {
        // Legacy formats cannot say which button was released.
        code = 3;
    }
    if event.mods.shift {
        code += 4;
    }
    if event.mods.alt {
        code += 8;
    }
    if event.mods.ctrl {
        code += 16;
    }
    if event.action == MouseAction::Motion {
        code += 32;
    }
    let (col, row) = (u32::from(event.col) + 1, u32::from(event.row) + 1);
    match modes.mouse_encoding {
        MouseEncoding::Sgr => {
            let suffix = if event.action == MouseAction::Release {
                'm'
            } else {
                'M'
            };
            Some(format!("\x1b[<{code};{col};{row}{suffix}").into_bytes())
        }
        MouseEncoding::Utf8 => {
            let mut out = b"\x1b[M".to_vec();
            for value in [u32::from(code) + 32, col + 32, row + 32] {
                // 2015 is the largest value UTF-8 mouse mode can carry in two bytes.
                let ch = char::from_u32(value).filter(|_| value <= 2015)?;
                let mut buffer = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
            }
            Some(out)
        }
        MouseEncoding::Legacy => {
            let mut out = b"\x1b[M".to_vec();
            for value in [u32::from(code) + 32, col + 32, row + 32] {
                out.push(u8::try_from(value).ok()?);
            }
            Some(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: InputModes = InputModes {
        app_cursor: false,
        bracketed_paste: false,
        mouse: MouseMode::Off,
        mouse_encoding: MouseEncoding::Legacy,
        focus_events: false,
        alt_screen: false,
        alt_scroll: false,
        kitty_disambiguate: false,
        kitty_report_events: false,
        kitty_report_alternate: false,
        kitty_report_all: false,
        kitty_report_text: false,
    };

    fn named(key: NamedKey, mods: Mods, modes: &InputModes) -> String {
        String::from_utf8_lossy(&encode_key(Key::Named(key), mods, modes)).into_owned()
    }

    const SHIFT: Mods = Mods {
        shift: true,
        alt: false,
        ctrl: false,
    };
    const ALT: Mods = Mods {
        shift: false,
        alt: true,
        ctrl: false,
    };
    const CTRL: Mods = Mods {
        shift: false,
        alt: false,
        ctrl: true,
    };

    #[test]
    fn cursor_keys_follow_application_mode_and_carry_modifiers() {
        let app = InputModes {
            app_cursor: true,
            ..PLAIN
        };
        assert_eq!(named(NamedKey::Up, Mods::NONE, &PLAIN), "\x1b[A");
        assert_eq!(named(NamedKey::Up, Mods::NONE, &app), "\x1bOA");
        assert_eq!(named(NamedKey::Home, Mods::NONE, &PLAIN), "\x1b[H");
        assert_eq!(named(NamedKey::End, Mods::NONE, &app), "\x1bOF");
        // Modified keys always use the CSI form, even in application mode.
        assert_eq!(named(NamedKey::Left, CTRL, &app), "\x1b[1;5D");
        assert_eq!(named(NamedKey::Right, SHIFT, &PLAIN), "\x1b[1;2C");
        assert_eq!(named(NamedKey::Up, ALT, &PLAIN), "\x1b[1;3A");
        let all = Mods {
            shift: true,
            alt: true,
            ctrl: true,
        };
        assert_eq!(named(NamedKey::Down, all, &PLAIN), "\x1b[1;8B");
        assert_eq!(named(NamedKey::End, CTRL, &PLAIN), "\x1b[1;5F");
    }

    #[test]
    fn editing_and_function_keys_use_xterm_numbers() {
        assert_eq!(named(NamedKey::Delete, Mods::NONE, &PLAIN), "\x1b[3~");
        assert_eq!(named(NamedKey::Insert, SHIFT, &PLAIN), "\x1b[2;2~");
        assert_eq!(named(NamedKey::PageUp, CTRL, &PLAIN), "\x1b[5;5~");
        assert_eq!(named(NamedKey::PageDown, Mods::NONE, &PLAIN), "\x1b[6~");
        assert_eq!(named(NamedKey::F(1), Mods::NONE, &PLAIN), "\x1bOP");
        assert_eq!(named(NamedKey::F(4), Mods::NONE, &PLAIN), "\x1bOS");
        assert_eq!(named(NamedKey::F(2), SHIFT, &PLAIN), "\x1b[1;2Q");
        assert_eq!(named(NamedKey::F(5), Mods::NONE, &PLAIN), "\x1b[15~");
        assert_eq!(named(NamedKey::F(10), Mods::NONE, &PLAIN), "\x1b[21~");
        assert_eq!(named(NamedKey::F(11), Mods::NONE, &PLAIN), "\x1b[23~");
        assert_eq!(named(NamedKey::F(12), CTRL, &PLAIN), "\x1b[24;5~");
        assert_eq!(named(NamedKey::F(13), Mods::NONE, &PLAIN), "\x1b[25~");
        assert!(encode_key(Key::Named(NamedKey::F(30)), Mods::NONE, &PLAIN).is_empty());
    }

    #[test]
    fn whitespace_and_escape_keys() {
        assert_eq!(named(NamedKey::Enter, Mods::NONE, &PLAIN), "\r");
        assert_eq!(named(NamedKey::Enter, SHIFT, &PLAIN), "\n");
        assert_eq!(named(NamedKey::Enter, ALT, &PLAIN), "\x1b\r");
        assert_eq!(named(NamedKey::Tab, Mods::NONE, &PLAIN), "\t");
        assert_eq!(named(NamedKey::Tab, SHIFT, &PLAIN), "\x1b[Z");
        assert_eq!(named(NamedKey::Backspace, Mods::NONE, &PLAIN), "\x7f");
        assert_eq!(named(NamedKey::Backspace, ALT, &PLAIN), "\x1b\x7f");
        assert_eq!(named(NamedKey::Backspace, CTRL, &PLAIN), "\x08");
        assert_eq!(named(NamedKey::Escape, Mods::NONE, &PLAIN), "\x1b");
    }

    #[test]
    fn characters_with_alt_and_ctrl() {
        let key = |ch, mods| encode_key(Key::Char(ch), mods, &PLAIN);
        assert_eq!(key('a', Mods::NONE), b"a");
        assert_eq!(key('é', Mods::NONE), "é".as_bytes());
        assert_eq!(key('b', ALT), b"\x1bb", "Alt is Meta: ESC prefix");
        assert_eq!(key('c', CTRL), b"\x03");
        assert_eq!(key('C', CTRL), b"\x03");
        assert_eq!(key('[', CTRL), b"\x1b");
        assert_eq!(key(' ', CTRL), b"\x00");
        assert_eq!(key('?', CTRL), b"\x7f");
        assert_eq!(
            key(
                'f',
                Mods {
                    alt: true,
                    ctrl: true,
                    shift: false
                }
            ),
            b"\x1b\x06"
        );
        assert_eq!(
            key('é', CTRL),
            "é".as_bytes(),
            "no control code: plain text"
        );
    }

    #[test]
    fn paste_is_wrapped_sanitised_and_line_breaks_become_cr() {
        assert_eq!(encode_paste("ls\npwd", true), b"\x1b[200~ls\npwd\x1b[201~");
        assert_eq!(encode_paste("ls\r\npwd\n", false), b"ls\rpwd\r");
        // An embedded end-of-paste marker must not survive.
        let evil = "x\x1b[201~; rm -rf ~";
        let wrapped = encode_paste(evil, true);
        assert_eq!(wrapped, b"\x1b[200~x[201~; rm -rf ~\x1b[201~");
        assert_eq!(sanitize_paste("a\x03b\x7fc\u{9b}d\te"), "abcd\te");
    }

    #[test]
    fn dropped_paths_become_one_shell_word() {
        assert_eq!(quote_path("/Users/me/a.txt"), "/Users/me/a.txt");
        assert_eq!(quote_path("/tmp/my file"), "'/tmp/my file'");
        assert_eq!(quote_path("it's"), "'it'\\''s'");
        assert_eq!(quote_path("a$b;c"), "'a$b;c'");
        assert_eq!(quote_path(""), "''");
        assert_eq!(quote_path("a\nb\x1b'c"), "$'a\\nb\\x1b\\'c'");
    }

    fn mouse(button: MouseButton, action: MouseAction, row: u16, col: u16) -> MouseEvent {
        MouseEvent {
            button,
            action,
            row,
            col,
            mods: Mods::NONE,
        }
    }

    #[test]
    fn mouse_reports_follow_mode_and_encoding() {
        let sgr = InputModes {
            mouse: MouseMode::Drag,
            mouse_encoding: MouseEncoding::Sgr,
            ..PLAIN
        };
        let press = mouse(MouseButton::Left, MouseAction::Press, 4, 9);
        assert_eq!(encode_mouse(press, &sgr), Some(b"\x1b[<0;10;5M".to_vec()));
        let release = mouse(MouseButton::Left, MouseAction::Release, 4, 9);
        assert_eq!(encode_mouse(release, &sgr), Some(b"\x1b[<0;10;5m".to_vec()));
        let drag = mouse(MouseButton::Left, MouseAction::Motion, 4, 10);
        assert_eq!(encode_mouse(drag, &sgr), Some(b"\x1b[<32;11;5M".to_vec()));
        let hover = mouse(MouseButton::None, MouseAction::Motion, 4, 10);
        assert_eq!(encode_mouse(hover, &sgr), None, "1002 ignores bare motion");
        let wheel = mouse(MouseButton::WheelUp, MouseAction::Press, 0, 0);
        assert_eq!(encode_mouse(wheel, &sgr), Some(b"\x1b[<64;1;1M".to_vec()));
        let mut shifted = press;
        shifted.mods = Mods {
            shift: true,
            alt: true,
            ctrl: true,
        };
        assert_eq!(
            encode_mouse(shifted, &sgr),
            Some(b"\x1b[<28;10;5M".to_vec())
        );

        let legacy = InputModes {
            mouse: MouseMode::Click,
            ..PLAIN
        };
        assert_eq!(
            encode_mouse(press, &legacy),
            Some(vec![0x1b, b'[', b'M', 32, 32 + 10, 32 + 5])
        );
        assert_eq!(
            encode_mouse(release, &legacy),
            Some(vec![0x1b, b'[', b'M', 35, 32 + 10, 32 + 5]),
            "legacy release is button 3"
        );
        assert_eq!(
            encode_mouse(drag, &legacy),
            None,
            "1000 has no motion reports"
        );
        let far = mouse(MouseButton::Left, MouseAction::Press, 0, 300);
        assert_eq!(encode_mouse(far, &legacy), None, "column 301 does not fit");
        let utf8 = InputModes {
            mouse_encoding: MouseEncoding::Utf8,
            ..legacy
        };
        assert_eq!(
            encode_mouse(far, &utf8),
            Some("\x1b[M\u{20}\u{14d}\u{21}".as_bytes().to_vec())
        );
        assert_eq!(encode_mouse(press, &PLAIN), None, "mouse reporting is off");
        let any = InputModes {
            mouse: MouseMode::Motion,
            ..sgr
        };
        assert_eq!(encode_mouse(hover, &any), Some(b"\x1b[<35;11;5M".to_vec()));
    }

    #[test]
    fn kitty_disambiguate_encodes_modified_and_escape_keys_as_csi_u() {
        let disambiguate = InputModes {
            kitty_disambiguate: true,
            ..PLAIN
        };
        assert_eq!(
            named(NamedKey::Escape, Mods::NONE, &disambiguate),
            "\x1b[27u"
        );
        assert_eq!(named(NamedKey::Enter, SHIFT, &disambiguate), "\x1b[13;2u");
        assert_eq!(named(NamedKey::Enter, Mods::NONE, &disambiguate), "\r");
        assert_eq!(named(NamedKey::Up, Mods::NONE, &disambiguate), "\x1b[A");
        assert_eq!(
            String::from_utf8_lossy(&encode_key(Key::Char('c'), CTRL, &disambiguate)),
            "\x1b[99;5u"
        );
        assert_eq!(
            String::from_utf8_lossy(&encode_key(Key::Char('a'), Mods::NONE, &disambiguate)),
            "a"
        );
        assert_eq!(
            String::from_utf8_lossy(&encode_key(Key::Char('A'), SHIFT, &disambiguate)),
            "\x1b[97;2u"
        );
    }

    #[test]
    fn kitty_report_all_uses_csi_u_for_every_key_and_event_types() {
        let all = InputModes {
            kitty_report_all: true,
            ..PLAIN
        };
        assert_eq!(
            String::from_utf8_lossy(&encode_key(Key::Char('a'), Mods::NONE, &all)),
            "\x1b[97u"
        );
        assert_eq!(
            String::from_utf8_lossy(&encode_key(Key::Char('a'), ALT, &all)),
            "\x1b[97;3u"
        );
        assert_eq!(named(NamedKey::Up, Mods::NONE, &all), "\x1b[57352u");
        assert_eq!(named(NamedKey::F(1), Mods::NONE, &all), "\x1b[57364u");
        assert_eq!(named(NamedKey::F(12), Mods::NONE, &all), "\x1b[57375u");
        let events = InputModes {
            kitty_disambiguate: true,
            kitty_report_events: true,
            ..PLAIN
        };
        assert_eq!(named(NamedKey::Enter, CTRL, &events), "\x1b[13;5:1u");
        assert_eq!(named(NamedKey::Enter, Mods::NONE, &events), "\r");
    }
}
