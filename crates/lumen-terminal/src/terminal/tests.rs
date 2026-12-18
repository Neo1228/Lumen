//! Session tests: PTY I/O, resize, exit handling and process-tree kill.

use super::*;
use crate::testutil::{is_pid_alive as pid_alive, wait_for};

/// Spawn `/bin/sh` on a PTY. A missing PTY is an environment error, not a pass.
#[cfg(unix)]
fn spawn_shell(rows: u16, cols: u16) -> TerminalSession {
    let cwd = std::env::temp_dir();
    match TerminalSession::spawn_program(&cwd, "/bin/sh", rows, cols) {
        Ok(session) => session,
        Err(error) => panic!("cannot spawn /bin/sh on a pty (is /dev/ptmx available?): {error}"),
    }
}

#[test]
#[cfg(unix)]
fn pty_echoes_command_output() {
    let mut session = spawn_shell(20, 80);
    session.write(b"echo LUMEN_PTY_OK\n");
    wait_for("the echoed command output", || {
        session.poll();
        session.lines().join("\n").matches("LUMEN_PTY_OK").count() >= 2
    });
}

/// Start a shell with a background job and return the session and the job pid.
#[cfg(unix)]
fn shell_with_background_job() -> (TerminalSession, u32) {
    shell_running(b"sleep 997 &\n")
}

/// The pid in a `BGPID=<pid>=END` line, which an interactive shell may prefix with its prompt.
#[cfg(unix)]
fn background_pid(line: &str) -> Option<u32> {
    let start = line.find("BGPID=")? + "BGPID=".len();
    let rest = &line[start..];
    let end = rest
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse::<u32>().ok()
}

/// Start a shell, send `start` (it must background a job) and return the
/// session and the job's pid.
#[cfg(unix)]
fn shell_running(start: &[u8]) -> (TerminalSession, u32) {
    let mut session = spawn_shell(20, 120);
    session.write(start);
    session.write(b"echo BGPID=$!=END\n");
    let mut found = None;
    wait_for("the shell to print the background pid", || {
        session.poll();
        found = session.lines().iter().find_map(|line| background_pid(line));
        found.is_some()
    });
    let Some(pid) = found else {
        panic!("background pid missing after the wait succeeded");
    };
    (session, pid)
}

/// Wait until `pid` is gone.
#[cfg(unix)]
fn wait_gone(pid: u32, what: &str) {
    wait_for(what, || !pid_alive(pid));
}

#[test]
#[cfg(unix)]
fn dropping_a_session_leaves_no_background_children() {
    let (session, pid) = shell_with_background_job();
    assert!(pid_alive(pid));
    drop(session);
    wait_gone(pid, "background child leaked after drop");
}

#[test]
#[cfg(unix)]
fn kill_reaps_the_whole_process_tree() {
    let (mut session, pid) = shell_with_background_job();
    session.kill();
    wait_gone(pid, "background child leaked after kill");
}

#[test]
#[cfg(unix)]
fn kill_reaches_job_control_jobs_that_a_hangup_would_miss() {
    // `set -m` moves the job into its own process group.
    let (mut session, pid) = shell_running(b"set -m; sleep 996 &\n");
    assert!(pid_alive(pid));
    session.kill();
    wait_gone(pid, "job-control job leaked after kill");
}

#[test]
#[cfg(unix)]
fn restart_sequence_kill_then_drop_does_not_resweep() {
    // `terminal_restart` kills the session and then drops it.
    let (mut session, pid) = shell_with_background_job();
    session.kill();
    assert!(session.killed);
    drop(session);
    wait_gone(pid, "background child leaked after kill and drop");
}

#[test]
#[cfg(unix)]
fn foreground_busy_tracks_a_running_command() {
    let mut session = spawn_shell(20, 80);
    // An idle prompt is not busy; wait for the shell to have started first.
    session.write(b"echo READY\n");
    wait_for("the shell prompt", || {
        session.poll();
        session.lines().join("\n").matches("READY").count() >= 2
    });
    // Readiness is already latched by the polling above: an idle shell is not busy.
    assert!(!session.foreground_busy());
    session.write(b"sleep 600\n");
    wait_for("a foreground sleep to read as busy", || {
        session.foreground_busy()
    });
    session.kill();
}

#[test]
#[cfg(unix)]
fn kill_is_idempotent_and_the_second_call_skips_the_session_sweep() {
    let mut session = spawn_shell(20, 80);
    assert!(!session.killed);
    session.kill();
    assert!(session.killed);
    session.kill();
    assert!(session.killed);
    wait_for("a killed shell to read as exited", || {
        session.poll();
        session.exited
    });
}

#[test]
#[cfg(unix)]
fn poll_flags_exit_and_later_writes_and_busy_checks_are_harmless() {
    let mut session = spawn_shell(20, 80);
    session.write(b"exit\n");
    wait_for("poll to observe the shell exit", || {
        session.poll();
        session.exited
    });
    session.write(b"echo ignored\n");
    session.resize(30, 100);
    assert!(!session.foreground_busy());
    session.poll(); // the resize reflowed the screen
    assert!(
        !session.poll(),
        "an exited session reports no further change"
    );
    // Drop on an exited session must not hang or panic.
}

#[test]
fn spawn_reports_a_missing_program_or_working_directory() {
    let cwd = std::env::temp_dir();
    let missing = TerminalSession::spawn_program(&cwd, "/definitely/not/a/shell", 20, 80);
    assert!(missing.is_err(), "missing program must fail to spawn");
    let bad_cwd = Path::new("/definitely/not/a/dir");
    assert!(TerminalSession::spawn_program(bad_cwd, "/bin/sh", 20, 80).is_err());
}

#[test]
fn clamp_grid_bounds_both_axes() {
    assert_eq!(clamp_grid(0, 0), (MIN_ROWS, MIN_COLS));
    assert_eq!(clamp_grid(24, 80), (24, 80));
    assert_eq!(clamp_grid(u16::MAX, u16::MAX), (MAX_ROWS, MAX_COLS));
}

#[test]
fn resize_clamps_and_ignores_unchanged_grid() {
    let mut session = spawn_shell(20, 80);
    assert_eq!((session.rows, session.cols), (20, 80));
    session.resize(20, 80);
    assert_eq!(session.screen_cells().len(), 20);
    assert_eq!(session.screen_cells()[0].len(), 80);
    session.resize(1, 1);
    assert_eq!((session.rows, session.cols), (6, 30));
    session.resize(999, 999);
    assert_eq!((session.rows, session.cols), (80, 240));
    assert_eq!(session.screen_cells().len(), 80);
    session.resize(80, 240);
    assert_eq!(session.screen_cells().len(), 80);
    session.kill();
}

#[test]
#[cfg(unix)]
fn killing_a_session_ends_its_reader_thread() {
    let mut session = spawn_shell(20, 80);
    assert!(
        session
            .reader
            .as_ref()
            .is_some_and(|reader| !reader.is_finished()),
        "reader blocks on the pty while the shell lives"
    );
    session.kill();
    wait_for(
        "the reader thread to end once the shell tree is gone",
        || {
            session.poll();
            session.reader.as_ref().is_some_and(JoinHandle::is_finished)
        },
    );
}

#[test]
#[cfg(unix)]
fn dropping_a_session_ends_its_writer_thread_even_when_the_reader_blocks() {
    let mut session = spawn_shell(20, 80);
    // Stop the real shell and reader, then stand in a blocked reader that keeps a clone of
    // the input sender: the writer must still end when the session drops.
    session.kill();
    let real_reader = session.reader.take().expect("reader handle");
    wait_for("the real reader to end after kill", || {
        real_reader.is_finished()
    });
    let _ = real_reader.join();
    let keep_input = session.input.as_ref().expect("input sender").clone();
    // The writer owns the receiver; a live writer means sending still succeeds after drop.
    let probe = keep_input.clone();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (started_tx, started_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let blocker = thread::spawn(move || {
        let _keep = keep_input;
        let _ = started_tx.send(());
        let _ = release_rx.recv();
        let _ = done_tx.send(());
    });
    assert!(started_rx.recv().is_ok(), "blocked reader did not start");
    assert!(
        !blocker.is_finished(),
        "the blocked reader must still be running"
    );
    session.reader = Some(blocker);
    assert!(
        session
            .writer
            .as_ref()
            .is_some_and(|writer| !writer.is_finished()),
        "the writer thread must be running"
    );
    drop(session);
    assert!(
        probe.send(Vec::new()).is_err(),
        "writer thread leaked after drop"
    );
    let _ = release_tx.send(());
    wait_for("the blocked reader to end after release", || {
        done_rx.try_recv().is_ok()
    });
}

#[test]
#[cfg(unix)]
fn dropping_a_busy_session_does_not_hang_on_the_reader() {
    let mut session = spawn_shell(20, 80);
    // The reader is busy parsing a flood when the session is dropped.
    session.write(b"echo START; yes lumen | head -c 4000000\n");
    wait_for("the busy command to produce output", || {
        session.poll();
        session.lines().iter().any(|line| line.trim() == "lumen")
    });
    // `drop` runs on a helper thread: the test proves it returns, with a ceiling instead of a latency bound.
    let (done, finished) = mpsc::channel();
    thread::spawn(move || {
        drop(session);
        let _ = done.send(());
    });
    assert!(
        finished.recv_timeout(crate::testutil::CEILING).is_ok(),
        "dropping a busy session hung on the reader"
    );
}

/// Print `count` numbered rows plus one URL in a fresh shell and wait for the last one.
#[cfg(unix)]
fn session_with_history(count: u32) -> TerminalSession {
    let mut session = spawn_shell(6, 60);
    session.write(
        format!("i=0; while [ $i -lt {count} ]; do echo row$i; i=$((i+1)); done; echo https://lumen.test/x; echo DONE\n")
            .as_bytes(),
    );
    wait_for("the history to print", || {
        session.poll();
        session.lines().iter().any(|line| line.trim() == "DONE")
    });
    session
}

#[test]
#[cfg(unix)]
fn scrolling_back_shows_history_and_typing_returns_to_the_live_screen() {
    let mut session = session_with_history(60);
    assert_eq!(session.view_offset(), 0);
    assert!(session.history_len() > 40, "{}", session.history_len());
    let live_text = session.lines().join("\n");
    assert!(
        !live_text.contains("row0\n"),
        "row0 is long gone from the live screen"
    );

    session.scroll_view(1_000);
    assert_eq!(
        session.view_offset(),
        session.history_len(),
        "clamped to the history"
    );
    let top: String = session
        .screen_cells()
        .iter()
        .map(|row| row.iter().map(|cell| cell.ch).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(top.contains("row"), "history rows are drawn: {top}");
    assert!(
        !session.cursor_visible(),
        "the cursor is hidden while scrolled"
    );
    assert_eq!(
        session.lines().join("\n"),
        live_text,
        "snapshots always use the live screen"
    );

    session.scroll_view(-3);
    assert_eq!(session.view_offset(), session.history_len() - 3);
    session.scroll_view(-10_000);
    assert_eq!(session.view_offset(), 0);

    session.scroll_view(5);
    session.write(b"");
    assert_eq!(session.view_offset(), 0, "typing returns to the bottom");
}

#[test]
#[cfg(unix)]
fn find_reveals_old_output_and_link_at_finds_a_printed_url() {
    let mut session = session_with_history(60);
    let hits = session.find("row3");
    assert!(hits.len() >= 11, "row3, row30..row39: {}", hits.len());
    let first = &hits[0];
    session.reveal_line(first.line);
    assert!(session.view_offset() > 0);
    let shown = session
        .screen_cells()
        .iter()
        .map(|row| row.iter().map(|cell| cell.ch).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(shown.contains("row3"), "the match is on screen: {shown}");

    session.scroll_to_bottom();
    let row = session
        .lines()
        .iter()
        .position(|line| line.starts_with("https://lumen.test/x"))
        .and_then(|row| u16::try_from(row).ok())
        .unwrap_or(u16::MAX);
    assert_eq!(
        session.link_at(row, 3).map(|link| link.target).as_deref(),
        Some("https://lumen.test/x")
    );
    assert_eq!(session.link_at(row, 40), None);
    assert_eq!(session.links().len(), 1);
}
