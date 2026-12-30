//! The replay a daemon sends on attach rebuilds the screen, history and modes.

use super::replay::replay_bytes;
use super::*;

fn rebuilt(source: &Emulator, rows: u16, cols: u16) -> Emulator {
    let mut fresh = Emulator::new(rows, cols);
    fresh.feed(&replay_bytes(source));
    fresh
}

fn cells(emu: &mut Emulator) -> Vec<Vec<TerminalCell>> {
    emu.snapshot(&Overlay::default())
        .cells
        .iter()
        .map(|row| row.to_vec())
        .collect()
}

#[test]
fn replay_restores_history_colours_cursor_and_modes() {
    let mut source = Emulator::new(6, 30);
    for n in 0..12 {
        source.feed(format!("history {n}\r\n").as_bytes());
    }
    source.feed(b"\x1b[1;31mred bold\x1b[0m plain \x1b[38;2;1;2;3mtrue\x1b[0m\r\nlast");
    source.feed(b"\x1b[?2004h\x1b[?1h");
    let mut copy = rebuilt(&source, 6, 30);
    assert_eq!(copy.transcript(100), source.transcript(100));
    assert_eq!(copy.history(), source.history());
    assert_eq!(cells(&mut copy), cells(&mut source));
    let (before, after) = (source.modes(), copy.modes());
    assert!(after.bracketed_paste && after.app_cursor);
    assert_eq!(before, after);
    let cursor = |emu: &Emulator| emu.term.grid().cursor.point;
    assert_eq!(cursor(&copy), cursor(&source));
}

#[test]
fn replay_restores_the_alternate_screen_and_a_hidden_cursor() {
    let mut source = Emulator::new(6, 30);
    source.feed(b"main screen\r\n\x1b[?1049h\x1b[2J\x1b[3;4Halt text\x1b[?25l");
    let mut copy = rebuilt(&source, 6, 30);
    assert!(copy.modes().alt_screen);
    assert_eq!(copy.live_lines(), source.live_lines());
    assert_eq!(
        copy.snapshot(&Overlay::default()).cursor.is_some(),
        source.snapshot(&Overlay::default()).cursor.is_some()
    );
    // Leaving the alternate screen is possible afterwards (the program redraws then).
    copy.feed(b"\x1b[?1049l");
    assert!(!copy.modes().alt_screen);
}

/// A client that falls behind pauses the program; nothing is dropped, and the screen stays
/// usable while the reader waits.
#[cfg(unix)]
#[test]
fn a_full_tap_holds_the_program_back_and_loses_nothing() {
    const LAST: u32 = 100_000;
    let script = format!("sleep 0.3; seq 1 {LAST}");
    let mut session = TerminalSession::spawn_with_env_config(
        Path::new("/"),
        "/bin/sh",
        &["-c", &script],
        &[],
        24,
        80,
        TerminalConfig::default(),
    )
    .expect("a shell");
    let (tap, output) = mpsc::sync_channel(4);
    session.attach_tap(tap);
    thread::sleep(Duration::from_secs(1));
    // Far more than the queue and the kernel buffer hold, so `seq` is still writing.
    session.poll();
    assert!(session.exit_info().is_none(), "the program ran to its end");
    session.resize(30, 100);
    assert!(!session.lines().is_empty());

    let mut bytes = Vec::new();
    let last = format!("\n{LAST}\r\n");
    while !bytes.ends_with(last.as_bytes()) {
        let more = output
            .recv_timeout(Duration::from_secs(10))
            .expect("the rest of the output");
        bytes.extend(more);
    }
    let text = String::from_utf8(bytes).expect("digits");
    // Words, not lines: a tty whose writer had to wait may repeat the carriage return it adds.
    assert!(
        text.split_whitespace()
            .map(str::parse)
            .eq((1..=LAST).map(Ok)),
        "output was lost or reordered"
    );
}
