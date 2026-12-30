//! Predictive local echo against a real `/bin/sh` PTY.
//!
//! The shell stands in for a remote host: with the tty echo on it confirms predictions, with
//! `stty -echo` it never does, which is what a hidden password prompt looks like.

use super::*;
use lumen_common::testutil::{temp_dir, wait_for};

fn spawn_in(dir: &Path) -> TerminalSession {
    TerminalSession::spawn_with_env(
        dir,
        "/bin/sh",
        &[],
        &[("PS1", "P> "), ("ENV", "/dev/null")],
        12,
        70,
    )
    .unwrap_or_else(|err| panic!("cannot spawn /bin/sh on a pty: {err}"))
}

fn cell(session: &TerminalSession, row: u16, col: u16) -> TerminalCell {
    session.snapshot(&Overlay::default()).cells[usize::from(row)][usize::from(col)].clone()
}

#[test]
fn local_terminals_and_off_mode_draw_nothing() {
    let dir = temp_dir("predict-off");
    let mut session = spawn_in(&dir);
    wait_for("prompt", || {
        session.poll();
        session.lines().iter().any(|line| line.starts_with("P>"))
    });
    session.send(b"stty -echo\n");
    wait_for("echo off", || {
        session.poll();
        session
            .lines()
            .iter()
            .filter(|l| l.starts_with("P>"))
            .count()
            >= 2
    });
    // Not remote: typing predicts nothing even in Always mode.
    session.set_prediction(PredictMode::Always, PredictStyle::Underline);
    session.write(b"x");
    assert!(!session.predict.has_pending());
    // Remote but off: also nothing.
    session.set_remote(true);
    session.set_prediction(PredictMode::Off, PredictStyle::Underline);
    session.write(b"y");
    assert!(!session.predict.has_pending());
}

#[test]
fn unconfirmed_typing_is_underlined_then_dropped_when_no_echo_comes() {
    let dir = temp_dir("predict-echo");
    let mut session = spawn_in(&dir);
    session.set_remote(true);
    session.set_prediction(PredictMode::Always, PredictStyle::Underline);
    wait_for("prompt", || {
        session.poll();
        session.lines().iter().any(|line| line.starts_with("P>"))
    });
    // The first key is tentative: it is confirmed by the echo before anything is drawn.
    session.write(b"e");
    wait_for("echo of the first key", || {
        session.poll();
        !session.predict.has_pending()
    });
    let (row, col) = session.cursor();
    assert_eq!(
        cell(&session, row, col - 1).ch,
        'e',
        "the real echo is on screen"
    );
    assert_eq!(cell(&session, row, col - 1).underline, Underline::None);
    // Backspace is predicted as an erase and confirmed by the shell's `\b \b`.
    session.write(&[0x7f]);
    wait_for("erase confirmed", || {
        session.poll();
        !session.predict.has_pending()
    });
    // Now silence the echo (without telling the predictor) and type: the key is drawn at once,
    // underlined, although the shell prints nothing.
    session.send(b"stty -echo\n");
    wait_for("second prompt", || {
        session.poll();
        session
            .lines()
            .iter()
            .filter(|l| l.starts_with("P>"))
            .count()
            >= 2
    });
    let (row, col) = session.cursor();
    session.write(b"x");
    assert!(session.predict.has_pending());
    let drawn = cell(&session, row, col);
    assert_eq!(drawn.ch, 'x');
    assert_eq!(drawn.underline, Underline::Single);
    let cursor = session
        .snapshot(&Overlay::default())
        .cursor
        .map(|c| (c.row, c.col));
    assert_eq!(
        cursor,
        Some((row, col + 1)),
        "the cursor moves with the prediction"
    );
    // No echo ever arrives: the deadline drops it and the real (empty) cell shows again.
    wait_for("prediction expiry", || {
        session.poll();
        !session.predict.has_pending()
    });
    assert_eq!(cell(&session, row, col).ch, ' ');
}

#[test]
fn dim_and_plain_styles_mark_the_cell_differently() {
    let dir = temp_dir("predict-style");
    let mut session = spawn_in(&dir);
    session.set_remote(true);
    session.set_prediction(PredictMode::Always, PredictStyle::Dim);
    wait_for("prompt", || {
        session.poll();
        session.lines().iter().any(|line| line.starts_with("P>"))
    });
    session.write(b"e");
    wait_for("confirmed", || {
        session.poll();
        !session.predict.has_pending()
    });
    session.send(b"stty -echo\n");
    wait_for("second prompt", || {
        session.poll();
        session
            .lines()
            .iter()
            .filter(|l| l.starts_with("P>"))
            .count()
            >= 2
    });
    let (row, col) = session.cursor();
    session.write(b"z");
    let dim = cell(&session, row, col);
    assert!(dim.dim && dim.underline == Underline::None);
    session.set_prediction(PredictMode::Always, PredictStyle::Plain);
    // A style change alone keeps the tracked prediction; the mark is plain now.
    let plain = cell(&session, row, col);
    assert!(!plain.dim && plain.underline == Underline::None);
    assert_eq!(plain.ch, 'z');
}
