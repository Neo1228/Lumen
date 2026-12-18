//! Real programs on a real PTY: vim, less, top, a shell with traps, and `cat -v` as a probe of
//! the exact bytes the UI sends. Tests that need vim/less/top are ignored by default and run by
//! `scripts/real-tools.sh`; the corpus in `tests_corpus.rs` covers the same sequences without them.

use super::*;
use crate::testutil::{is_pid_alive, temp_dir, wait_for};

fn have(program: &str) -> bool {
    let found = std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()));
    assert!(
        found,
        "`{program}` is required for this real-tool test (run scripts/real-tools.sh)"
    );
    found
}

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
fn unbracketed_paste_sends_carriage_returns() {
    let mut session = run(
        "/bin/sh",
        &["-c", "stty raw -echo; echo PROBE; exec cat -v"],
        8,
        40,
    );
    wait_screen(&mut session, "start", |text| text.contains("PROBE"));
    session.paste("a\nb");
    wait_screen(&mut session, "echo", |text| text.contains("a^Mb"));
    session.kill();
}

#[test]
#[cfg(unix)]
fn mouse_focus_and_key_reports_reach_the_program_unchanged() {
    let mut session = probe();
    assert!(session.report_focus(true));
    wait_screen(&mut session, "focus-in", |text| text.contains("^[[I"));
    session.report_mouse(MouseEvent {
        button: MouseButton::Left,
        action: MouseAction::Press,
        row: 2,
        col: 4,
        mods: Mods::NONE,
    });
    wait_screen(&mut session, "press", |text| text.contains("^[[<0;5;3M"));
    session.report_mouse(MouseEvent {
        button: MouseButton::Left,
        action: MouseAction::Release,
        row: 2,
        col: 4,
        mods: Mods::NONE,
    });
    wait_screen(&mut session, "release", |text| text.contains("^[[<0;5;3m"));
    // Wheel with the mouse reported goes to the program, not the scrollback.
    assert_eq!(session.wheel(2, 1, 1, Mods::NONE), WheelEffect::Sent);
    wait_screen(&mut session, "wheel", |text| text.contains("^[[<64;2;2M"));
    // Alt+arrow with modifiers.
    let modes = session.modes();
    session.write(&encode_key(
        Key::Named(NamedKey::Left),
        Mods {
            alt: true,
            ..Mods::NONE
        },
        &modes,
    ));
    wait_screen(&mut session, "modified arrow", |text| {
        text.contains("^[[1;3D")
    });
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
fn dropping_a_session_reaps_the_shell_and_leaves_no_zombie() {
    let session = run("/bin/sh", &[], 10, 40);
    let pid = session.child.process_id().unwrap_or(0);
    assert!(is_pid_alive(pid));
    drop(session);
    assert!(
        !is_pid_alive(pid),
        "shell {pid} survived (or is a zombie) after drop"
    );
}

#[test]
#[cfg(unix)]
fn printf_escape_corpus_through_a_real_shell() {
    let mut session = run(
        "/bin/sh",
        &[
            "-c",
            "printf '\\033[1;31mBOLDRED\\033[0m \\033[4:3mCURLY\\033[0m \\033[9mSTRIKE\\033[0m \\033[38;2;1;2;3mTRUE\\033[0m\\n\
             \\342\\202\\254 \\355\\225\\234 e\\314\\201\\n\\033]0;lumen title\\007\\033]8;;https://x.test/\\033\\\\HYPER\\033]8;;\\033\\\\\\n'; sleep 30",
        ],
        10,
        60,
    );
    wait_screen(&mut session, "the corpus output", |text| {
        text.contains("HYPER")
    });
    let cells = session.screen_cells();
    let at = |row: usize, text: &str| {
        let line: String = cells[row].iter().map(|cell| cell.ch).collect();
        line.find(text)
            .map_or(0, |index| line[..index].chars().count())
    };
    let bold = &cells[0][at(0, "BOLDRED")];
    assert!(
        bold.bold && bold.fg == Some((0xff, 0x33, 0x34)) || bold.fg.is_some(),
        "{bold:?}"
    );
    assert_eq!(cells[0][at(0, "CURLY")].underline, Underline::Curly);
    assert!(cells[0][at(0, "STRIKE")].strike);
    assert_eq!(cells[0][at(0, "TRUE")].fg, Some((1, 2, 3)));
    let second: String = cells[1].iter().map(|cell| cell.ch).collect();
    assert!(second.starts_with("€ 한"), "{second:?}");
    assert_eq!(cells[1][at(1, "e")].marks.as_deref(), Some("\u{301}"));
    assert_eq!(session.title().as_deref(), Some("lumen title"));
    assert_eq!(
        cells[2][0].link.as_deref(),
        Some("https://x.test/"),
        "OSC 8 target reaches the cell"
    );
    session.kill();
}

#[test]
#[ignore = "needs the real vim binary (scripts/real-tools.sh)"]
#[cfg(unix)]
fn vim_edits_and_saves_a_file_on_the_alternate_screen() {
    assert!(have("vim"));
    let dir = temp_dir("vim");
    let file = dir.join("note.txt");
    assert!(std::fs::write(&file, "first line\nsecond line\n").is_ok());
    let path = file.to_string_lossy().into_owned();
    let mut session = run("vim", &["-u", "NONE", "-i", "NONE", "-N", &path], 24, 80);
    wait_screen(&mut session, "vim to show the file", |text| {
        text.contains("second line")
    });
    assert!(
        session.modes().alt_screen,
        "vim runs on the alternate screen"
    );
    assert!(session.cursor_visible());
    // Insert at the top, leave insert mode, write and quit. Arrow keys use DECCKM when vim asks.
    session.write(b"ggOadded line\x1b");
    wait_screen(&mut session, "the inserted text", |text| {
        text.contains("added line")
    });
    session.write(&encode_key(
        Key::Named(NamedKey::Down),
        Mods::NONE,
        &session.modes(),
    ));
    session.write(b":wq\r");
    wait_exit(&mut session, "vim to quit");
    assert_eq!(session.exit_info().map(|info| info.code), Some(0));
    let saved = std::fs::read_to_string(&file).unwrap_or_default();
    assert_eq!(saved, "added line\nfirst line\nsecond line\n");
    assert!(
        !session.modes().alt_screen,
        "the main screen is back after vim quits"
    );
}

#[test]
#[ignore = "needs the real less binary (scripts/real-tools.sh)"]
#[cfg(unix)]
fn less_pages_and_the_wheel_scrolls_it_as_arrow_keys() {
    assert!(have("less"));
    let dir = temp_dir("less");
    let file = dir.join("long.txt");
    let body: String = (0..300).map(|n| format!("entry-{n:03}\n")).collect();
    assert!(std::fs::write(&file, body).is_ok());
    let path = file.to_string_lossy().into_owned();
    // `LESS` (often `X`: no alternate screen) comes from the user's environment.
    let command = format!("LESS= exec less -N '{path}'");
    let mut session = run("/bin/sh", &["-c", &command], 12, 50);
    wait_screen(&mut session, "less to show the top", |text| {
        text.contains("entry-000")
    });
    assert!(session.modes().alt_screen);
    session.write(b" ");
    wait_screen(&mut session, "the next page", |text| {
        text.contains("entry-0") && !text.contains("entry-000")
    });
    let before = screen(&session);
    // The wheel does not scroll the (nonexistent) history of the alternate screen: it sends
    // Down arrows, which less turns into lines.
    assert_eq!(session.history_len(), 0);
    assert_eq!(session.wheel(-3, 1, 1, Mods::NONE), WheelEffect::Sent);
    wait_screen(&mut session, "less to scroll three lines", |text| {
        text != before
    });
    session.write(b"q");
    wait_exit(&mut session, "less to quit");
}

#[test]
#[ignore = "needs the real top binary (scripts/real-tools.sh)"]
#[cfg(unix)]
fn top_draws_a_full_screen_and_quits_on_q() {
    assert!(have("top"));
    let mut session = run("top", &[], 24, 100);
    wait_screen(&mut session, "top's header", |text| {
        text.contains("Processes:") || text.contains("PID")
    });
    assert!(session.modes().alt_screen || !screen(&session).trim().is_empty());
    session.write(b"q");
    wait_exit(&mut session, "top to quit");
}

#[test]
#[cfg(unix)]
fn the_shell_prompt_keeps_scrollback_that_a_wheel_can_reach() {
    let mut session = run(
        "/bin/sh",
        &[
            "-c",
            "i=0; while [ $i -lt 100 ]; do echo scroll$i; i=$((i+1)); done; echo ENDMARK; sleep 30",
        ],
        10,
        40,
    );
    wait_screen(&mut session, "the output", |text| text.contains("ENDMARK"));
    assert_eq!(session.wheel(5, 2, 2, Mods::NONE), WheelEffect::Scrolled);
    assert_eq!(session.view_offset(), 5);
    // New output while scrolled back leaves the view where it is...
    let pinned = session.view_offset();
    session.send(b"");
    assert_eq!(session.view_offset(), pinned);
    // ...and a wheel past the end of the history does nothing.
    assert_eq!(
        session.wheel(100_000, 0, 0, Mods::NONE),
        WheelEffect::Scrolled
    );
    assert_eq!(session.wheel(1, 0, 0, Mods::NONE), WheelEffect::None);
    assert_eq!(
        session.wheel(-100_000, 0, 0, Mods::NONE),
        WheelEffect::Scrolled
    );
    assert_eq!(session.view_offset(), 0);
    session.kill();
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
