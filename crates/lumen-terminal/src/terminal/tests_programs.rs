//! Real programs on a real PTY: vim, less, top, a shell with traps, and `cat -v` as a probe of
//! the exact bytes the UI sends. Tests that need vim/less/top are ignored by default and run by
//! `scripts/real-tools.sh`; the corpus in `tests_corpus.rs` covers the same sequences without them.

use super::*;
use lumen_common::testutil::{is_pid_alive, wait_for};

fn run(program: &str, args: &[&str], rows: u16, cols: u16) -> TerminalSession {
    let cwd = std::env::temp_dir();
    match TerminalSession::spawn_with_args(&cwd, program, args, rows, cols) {
        Ok(session) => session,
        Err(error) => panic!("cannot run {program} on a pty: {error}"),
    }
}

fn screen(session: &TerminalSession) -> String {
    session.lines().join("\n")
}

fn wait_screen(session: &mut TerminalSession, what: &str, mut cond: impl FnMut(&str) -> bool) {
    wait_for(what, || {
        session.poll();
        cond(&screen(session))
    });
}

fn wait_exit(session: &mut TerminalSession, what: &str) {
    wait_for(what, || {
        session.poll();
        session.exited
    });
}

/// A shell that switches on the DEC modes the UI reacts to, then shows every byte it receives
/// (`cat -v`: ESC is `^[`, CR is `^M`).
fn probe() -> TerminalSession {
    let mut session = run(
        "/bin/sh",
        &[
            "-c",
            "printf '\\033[?2004h\\033[?1004h\\033[?1002h\\033[?1006h'; stty raw -echo; echo PROBE; exec cat -v",
        ],
        10,
        60,
    );
    wait_screen(&mut session, "the probe to start", |text| {
        text.contains("PROBE")
    });
    wait_for("the probe modes", || {
        session.poll();
        let modes = session.modes();
        modes.bracketed_paste && modes.focus_events && modes.mouse == MouseMode::Drag
    });
    session
}

#[test]
#[cfg(unix)]
fn bracketed_paste_wraps_and_neutralises_embedded_end_markers() {
    let mut session = probe();
    session.paste("one\ntwo\x1b[201~three");
    wait_screen(&mut session, "the paste echo", |text| {
        text.contains("three")
    });
    let text = screen(&session);
    assert!(text.contains("^[[200~one"), "{text}");
    assert!(
        text.contains("two[201~three^[[201~"),
        "marker defanged: {text}"
    );
    session.kill();
}

#[test]
#[cfg(unix)]
fn the_shell_sees_each_resize_as_sigwinch_with_the_new_size() {
    let mut session = run(
        "/bin/sh",
        &[
            "-c",
            "trap 'echo SIZE $(stty size)' WINCH; echo SIZE $(stty size); while :; do sleep 0.05; done",
        ],
        20,
        80,
    );
    wait_screen(&mut session, "the first size", |text| {
        text.contains("SIZE 20 80")
    });
    session.resize(31, 101);
    wait_screen(&mut session, "the size after resize", |text| {
        text.contains("SIZE 31 101")
    });
    session.resize(25, 50);
    wait_screen(&mut session, "the second resize", |text| {
        text.contains("SIZE 25 50")
    });
    session.kill();
}

#[test]
#[cfg(unix)]
fn exit_codes_and_signals_are_reported_and_the_shell_is_reaped() {
    let mut session = run("/bin/sh", &["-c", "exit 3"], 10, 40);
    let pid = session.child.process_id().unwrap_or(0);
    wait_exit(&mut session, "exit 3");
    let info = session.exit_info().cloned();
    assert_eq!(info.as_ref().map(|info| info.code), Some(3));
    assert_eq!(
        info.map(|info| info.describe()).as_deref(),
        Some("exited with code 3")
    );
    assert!(
        !is_pid_alive(pid),
        "no zombie: the exited shell was waited for"
    );

    let mut killed = run("/bin/sh", &["-c", "kill -9 $$"], 10, 40);
    wait_exit(&mut killed, "kill -9");
    let info = killed.exit_info().cloned();
    assert!(
        info.as_ref().is_some_and(|info| info.signal.is_some()),
        "{info:?}"
    );
    assert!(info.is_some_and(|info| info.describe().starts_with("killed by")));
}

#[test]
#[cfg(unix)]
fn queries_are_answered_on_the_pty_so_programs_do_not_wait() {
    // Raw mode first (so the replies are not line-buffered), then the queries, then show what
    // came back: device attributes, the cursor position and the background colour.
    let mut session = run(
        "/bin/sh",
        &[
            "-c",
            "stty raw -echo; printf 'ready\\033[c\\033[6n\\033]11;?\\033\\\\'; exec cat -v",
        ],
        10,
        80,
    );
    wait_screen(&mut session, "the replies", |text| {
        text.contains("^[[?6") && text.contains("R") && text.contains("]11;rgb:")
    });
    let text = screen(&session);
    assert!(
        text.contains("^[]11;rgb:2828/2c2c/3434"),
        "dark theme background: {text}"
    );
    session.set_default_colors(DefaultColors::LIGHT);
    session.kill();
}
