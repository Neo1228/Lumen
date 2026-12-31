//! Escape-sequence corpus: bytes in, screen out, no PTY. Each case pins what xterm (and the
//! vttest screens it is based on) shows for the sequence; the PTY programs are in
//! `tests_programs.rs`.

use alacritty_terminal::event::Event;
use alacritty_terminal::grid::Dimensions;

use super::cells::{TerminalCell, Underline};
use super::emulator::{Emulator, Overlay, SelectKind};

fn emu(rows: u16, cols: u16, bytes: &str) -> Emulator {
    let mut emu = Emulator::new(rows, cols);
    emu.feed(bytes.as_bytes());
    emu
}

fn cell(emu: &mut Emulator, row: usize, col: usize) -> TerminalCell {
    emu.snapshot(&Overlay::default()).cells[row][col].clone()
}

fn rows(emu: &Emulator) -> Vec<String> {
    emu.live_lines()
}

/// Bytes the emulation wrote back to the program.
fn replies(emu: &mut Emulator) -> String {
    emu.take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::PtyWrite(text) => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn sgr_text_attributes() {
    let mut e = emu(
        3,
        40,
        "\x1b[1mB\x1b[0m\x1b[2mD\x1b[0m\x1b[3mI\x1b[0m\x1b[7mR\x1b[0m\x1b[9mS\x1b[0m\x1b[8mH\x1b[0m\x1b[5mK\x1b[0m",
    );
    let c = |e: &mut Emulator, col| cell(e, 0, col);
    assert!(c(&mut e, 0).bold);
    assert!(c(&mut e, 1).dim);
    assert!(c(&mut e, 2).italic);
    assert!(c(&mut e, 3).inverse);
    assert!(c(&mut e, 4).strike);
    assert!(c(&mut e, 5).hidden);
    // Blink is parsed and deliberately ignored: the cell is plain.
    let blink = c(&mut e, 6);
    assert_eq!(blink.ch, 'K');
    assert!(!blink.bold && !blink.dim && !blink.inverse && blink.underline == Underline::None);
}

#[test]
fn colours_256_truecolor_and_palette_resets() {
    let mut e = emu(
        2,
        40,
        "\x1b[31mA\x1b[91mB\x1b[38;5;196mC\x1b[38;2;10;20;30;48;2;40;50;60mD\x1b[39;49mE\x1b[48;5;232mF",
    );
    assert_eq!(cell(&mut e, 0, 0).fg, Some((0xcc, 0x66, 0x66)));
    assert_eq!(cell(&mut e, 0, 1).fg, Some((0xff, 0x33, 0x34)));
    assert_eq!(cell(&mut e, 0, 2).fg, Some((0xff, 0x00, 0x00)));
    let d = cell(&mut e, 0, 3);
    assert_eq!((d.fg, d.bg), (Some((10, 20, 30)), Some((40, 50, 60))));
    let reset = cell(&mut e, 0, 4);
    assert_eq!((reset.fg, reset.bg), (None, None));
    assert_eq!(cell(&mut e, 0, 5).bg, Some((8, 8, 8)));
    // Colon-separated truecolor (ITU T.416) works as well.
    let mut colon = emu(2, 20, "\x1b[38:2::7:8:9mX");
    assert_eq!(cell(&mut colon, 0, 0).fg, Some((7, 8, 9)));
}

#[test]
fn alternate_screen_restores_the_main_screen_and_cursor() {
    let mut e = emu(4, 20, "main\x1b[?1049h\x1b[2J\x1b[Halt");
    assert_eq!(rows(&e)[0], "alt");
    assert!(e.modes().alt_screen);
    e.feed(b"\x1b[?1049l");
    assert!(!e.modes().alt_screen);
    assert_eq!(rows(&e)[0], "main");
    assert_eq!(e.term.grid().cursor.point.column.0, 4, "cursor restored");
    // The alternate screen has no scrollback.
    let mut alt = emu(3, 10, "\x1b[?1049h");
    for n in 0..20 {
        alt.feed(format!("l{n}\r\n").as_bytes());
    }
    assert_eq!(alt.history(), 0);
}

#[test]
fn scroll_regions_confine_scrolling() {
    // Rows 2-3 (1-based) scroll; row 1 and row 4 stay.
    let mut e = emu(4, 10, "top\r\n a\r\n b\r\nbot\x1b[2;3r\x1b[3;1H\n\n");
    let lines = rows(&e);
    assert_eq!(lines[0], "top");
    assert_eq!(
        lines[3], "bot",
        "outside the region nothing moved: {lines:?}"
    );
    assert_eq!(lines[1], "", "region scrolled up and cleared: {lines:?}");
    e.feed(b"\x1b[r\x1b[1;1H");
    assert_eq!(e.term.grid().cursor.point.line.0, 0);
}

#[test]
fn insert_and_delete_lines_and_characters() {
    let e = emu(4, 12, "abc\r\ndef\r\nghi\x1b[2;1H\x1b[L");
    assert_eq!(&rows(&e)[..4], ["abc", "", "def", "ghi"]);
    let e = emu(4, 12, "abc\r\ndef\r\nghi\x1b[2;1H\x1b[M");
    assert_eq!(&rows(&e)[..3], ["abc", "ghi", ""]);
    let e = emu(2, 12, "abcdef\x1b[1;3H\x1b[2P");
    assert_eq!(rows(&e)[0], "abef");
    let e = emu(2, 12, "abcdef\x1b[1;3H\x1b[2@");
    assert_eq!(rows(&e)[0], "ab  cdef");
    let e = emu(2, 12, "abcdef\x1b[1;3H\x1b[2X");
    assert_eq!(rows(&e)[0], "ab  ef");
}

#[test]
fn wide_characters_and_emoji_take_two_cells() {
    let mut e = emu(2, 12, "a한😀b");
    let hangul = cell(&mut e, 0, 1);
    assert_eq!((hangul.ch, hangul.width), ('한', 2));
    assert_eq!(cell(&mut e, 0, 2).width, 0, "right half draws nothing");
    let emoji = cell(&mut e, 0, 3);
    assert_eq!((emoji.ch, emoji.width), ('😀', 2));
    assert_eq!(cell(&mut e, 0, 5).ch, 'b');
    assert_eq!(rows(&e)[0], "a한😀b");
}

#[test]
fn a_wide_character_that_does_not_fit_wraps_whole() {
    // 5 columns: "abcd" then a wide char needs two cells, so it moves to the next row.
    let e = emu(3, 5, "abcd한");
    assert_eq!(&rows(&e)[..2], ["abcd", "한"]);
}

#[test]
fn combining_marks_join_their_base_character() {
    let mut e = emu(2, 10, "e\u{301}x");
    let accented = cell(&mut e, 0, 0);
    assert_eq!(accented.ch, 'e');
    assert_eq!(accented.marks.as_deref(), Some("\u{301}"));
    assert_eq!(cell(&mut e, 0, 1).ch, 'x', "the mark took no column");
    let mut text = String::new();
    accented.push_to(&mut text);
    assert_eq!(text, "e\u{301}");
    // Emoji ZWJ sequences and variation selectors stay on one cell.
    let mut flag = emu(2, 10, "\u{2764}\u{fe0f}!");
    assert_eq!(cell(&mut flag, 0, 0).ch, '\u{2764}');
}

#[test]
fn cursor_movement_and_addressing() {
    let e = emu(6, 20, "\x1b[3;5H");
    let point = e.term.grid().cursor.point;
    assert_eq!((point.line.0, point.column.0), (2, 4));
    let e = emu(6, 20, "\x1b[3;5H\x1b[2A\x1b[3C\x1b[1B\x1b[2D");
    let point = e.term.grid().cursor.point;
    assert_eq!((point.line.0, point.column.0), (1, 5));
    // Save and restore (DECSC/DECRC) keep position.
    let e = emu(6, 20, "\x1b[2;3H\x1b7\x1b[5;9H\x1b8");
    let point = e.term.grid().cursor.point;
    assert_eq!((point.line.0, point.column.0), (1, 2));
    // Origin mode makes rows relative to the scroll region.
    let e = emu(6, 20, "\x1b[3;5r\x1b[?6h\x1b[1;1H");
    assert_eq!(e.term.grid().cursor.point.line.0, 2);
}

#[test]
fn erase_in_display_and_line() {
    let e = emu(3, 10, "aaaa\r\nbbbb\r\ncccc\x1b[2;3H\x1b[J");
    assert_eq!(rows(&e), ["aaaa", "bb", ""]);
    let e = emu(3, 10, "aaaa\r\nbbbb\r\ncccc\x1b[3;3H\x1b[1J");
    assert_eq!(rows(&e), ["", "", "   c"]);
    let e = emu(3, 10, "aaaa\x1b[1;3H\x1b[K");
    assert_eq!(rows(&e)[0], "aa");
    let e = emu(3, 10, "aaaa\x1b[1;3H\x1b[1K");
    assert_eq!(rows(&e)[0], "   a");
}

#[test]
fn scrolling_pushes_rows_into_the_history() {
    let mut e = Emulator::new(3, 10);
    for n in 0..8 {
        e.feed(format!("row{n}\r\n").as_bytes());
    }
    assert_eq!(e.history(), 6);
    assert_eq!(e.line_text(alacritty_terminal::index::Line(-6)), "row0");
    // A clear that scrolls (CSI 3J) drops the history.
    e.feed(b"\x1b[3J");
    assert_eq!(e.history(), 0);
}

#[test]
fn device_queries_are_answered() {
    let mut e = emu(5, 20, "\x1b[3;4H\x1b[6n");
    assert_eq!(replies(&mut e), "\x1b[3;4R", "cursor position report");
    e.feed(b"\x1b[5n");
    assert_eq!(replies(&mut e), "\x1b[0n", "device status");
    e.feed(b"\x1b[c");
    assert!(
        replies(&mut e).starts_with("\x1b[?6"),
        "primary device attributes"
    );
    e.feed(b"\x1b[>c");
    assert!(
        replies(&mut e).starts_with("\x1b[>"),
        "secondary device attributes"
    );
}

#[test]
fn osc_title_and_osc52_arrive_as_events() {
    let mut e = emu(3, 20, "\x1b]2;my title\x07\x1b]52;c;aGVsbG8=\x07");
    let events = e.take_events();
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, Event::Title(t) if t == "my title"))
    );
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, Event::ClipboardStore(_, text) if text == "hello")),
        "OSC 52 copy is delivered"
    );
    // A clipboard read request is refused (copy-only): no ClipboardLoad event.
    e.feed(b"\x1b]52;c;?\x07");
    assert!(
        !e.take_events()
            .iter()
            .any(|ev| matches!(ev, Event::ClipboardLoad(..)))
    );
}

#[test]
fn osc8_marks_cells_with_their_target() {
    let mut e = emu(
        2,
        30,
        "\x1b]8;;https://x.test/a\x1b\\link\x1b]8;;\x1b\\ plain",
    );
    assert_eq!(cell(&mut e, 0, 0).link.as_deref(), Some("https://x.test/a"));
    assert_eq!(cell(&mut e, 0, 3).link.as_deref(), Some("https://x.test/a"));
    assert_eq!(cell(&mut e, 0, 5).link, None);
}

#[test]
fn resize_reflows_wrapped_lines_and_keeps_history() {
    let mut e = Emulator::new(4, 20);
    for n in 0..10 {
        e.feed(format!("line{n}\r\n").as_bytes());
    }
    e.feed(b"0123456789abcdefghij0123456789");
    let history = e.history();
    assert!(history >= 7);
    e.resize(4, 10);
    assert!(e.history() >= history, "narrowing never drops history");
    let lines = rows(&e);
    assert!(
        lines.iter().any(|line| line == "0123456789"),
        "the long line rewrapped: {lines:?}"
    );
    e.resize(4, 40);
    let lines = rows(&e);
    assert!(
        lines
            .iter()
            .any(|line| line == "0123456789abcdefghij0123456789"),
        "and joins again when widened: {lines:?}"
    );
    assert_eq!(e.line_text(e.term.topmost_line()), "line0");
}

#[test]
fn sync_updates_hold_back_until_ended() {
    let mut e = emu(3, 20, "\x1b[?2026hhidden");
    assert_eq!(
        rows(&e)[0],
        "",
        "inside a synchronized update the screen is not touched"
    );
    e.feed(b"\x1b[?2026l");
    assert_eq!(rows(&e)[0], "hidden");
}

#[test]
fn selection_by_word_line_and_range() {
    let mut e = emu(3, 30, "alpha beta gamma\r\nsecond line");
    e.select_start(0, 7, false, SelectKind::Word);
    assert_eq!(e.selected_text().as_deref(), Some("beta"));
    e.select_start(0, 7, false, SelectKind::Line);
    assert_eq!(e.selected_text().as_deref(), Some("alpha beta gamma\n"));
    e.select_start(0, 6, false, SelectKind::Simple);
    e.select_update(1, 5, true);
    assert_eq!(e.selected_text().as_deref(), Some("beta gamma\nsecond"));
    let snapshot = e.snapshot(&Overlay::default());
    assert!(snapshot.cells[0][6].selected && !snapshot.cells[0][5].selected);
    assert!(snapshot.cells[1][5].selected && !snapshot.cells[1][6].selected);
    e.select_all();
    let all = e.selected_text().unwrap_or_default();
    assert!(all.starts_with("alpha beta gamma\nsecond line"), "{all:?}");
    e.term.selection = None;
    assert_eq!(e.selected_text(), None);
}

#[test]
fn full_reset_clears_modes_and_screen() {
    let e = emu(3, 10, "text\x1b[?1h\x1b[?2004h\x1bc");
    assert_eq!(rows(&e)[0], "");
    let m = e.modes();
    assert!(!m.app_cursor && !m.bracketed_paste);
}

// A vttest-style subset (vttest menu 1: cursor movements, screen features; menu 2: terminal
// reports are in `device_queries_are_answered`). DECCOLM 80/132 switching (menu 1 test 3) is not
// supported by alacritty_terminal and a window-sized grid ignores it by design.

#[test]
fn vttest_cursor_stops_at_the_screen_and_region_edges() {
    let at = |e: &Emulator| {
        let p = e.term.grid().cursor.point;
        (p.line.0, p.column.0)
    };
    // CUU/CUD/CUF/CUB far past the edges clamp to the screen.
    assert_eq!(at(&emu(5, 10, "\x1b[3;3H\x1b[99A")), (0, 2));
    assert_eq!(at(&emu(5, 10, "\x1b[3;3H\x1b[99B")), (4, 2));
    assert_eq!(at(&emu(5, 10, "\x1b[3;3H\x1b[99C")), (2, 9));
    assert_eq!(at(&emu(5, 10, "\x1b[3;3H\x1b[99D")), (2, 0));
    // Addressing past the screen clamps.
    assert_eq!(at(&emu(5, 10, "\x1b[99;99H")), (4, 9));
}

#[test]
fn vttest_pending_wrap_at_the_last_column() {
    // Printing in the last column leaves the cursor there until the next character...
    let e = emu(3, 5, "abcde\x08x");
    assert_eq!(
        rows(&e)[0],
        "abcxe",
        "backspace moves from the last column, not from a wrapped row"
    );
    // ...which then wraps.
    let e = emu(3, 5, "abcdef");
    assert_eq!(&rows(&e)[..2], ["abcde", "f"]);
    // Cursor movement cancels the pending wrap.
    let e = emu(3, 5, "abcde\x1b[1Dx");
    assert_eq!(rows(&e)[0], "abcxe");
}

/// Where the process group cannot be asked (Windows), the marks say a tab is busy.
#[test]
fn shell_marks_tell_when_a_command_runs() {
    let prompt = "\x1b]133;A\x07PS> \x1b]133;B\x07";
    let mut e = emu(5, 40, prompt);
    assert!(!e.command_running(), "waiting at the prompt");
    e.feed(b"\x1b]133;C\x07");
    assert!(e.command_running(), "no output yet");
    e.feed(b"one\r\n\x1b[?1049h full screen \x1b[?1049l");
    assert!(e.command_running(), "through a full-screen program");
    e.feed(b"\x1b]133;D;0\x07");
    assert!(!e.command_running(), "finished");
    e.feed(prompt.as_bytes());
    e.feed(b"\x1b]133;C\x07");
    e.feed(prompt.as_bytes());
    assert!(!e.command_running(), "a new prompt without D ends it");
}

#[test]
fn a_shell_without_marks_is_never_busy() {
    assert!(!emu(5, 40, "C:\\> ping host\r\nreply\r\n").command_running());
}
