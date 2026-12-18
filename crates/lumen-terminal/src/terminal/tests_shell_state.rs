//! Session tests for what a shell leaves behind: its working directory, modes a crashed program
//! forgot to switch off, and clearing the screen.

use super::*;
use crate::testutil::{temp_dir, wait_for};

/// Fixed prompt so tests can tell when the shell is back at readline, not mid-command.
const PROMPT: &str = "LUMEN_PROMPT>";

fn spawn_in(dir: &Path) -> TerminalSession {
    match TerminalSession::spawn_with_env(
        dir,
        "/bin/sh",
        &[],
        &[("PS1", "LUMEN_PROMPT> "), ("ENV", "/dev/null")],
        20,
        80,
    ) {
        Ok(session) => session,
        Err(error) => panic!("cannot spawn /bin/sh on a pty (is /dev/ptmx available?): {error}"),
    }
}

#[test]
fn an_osc7_report_from_the_shell_is_kept_decoded() {
    let dir = temp_dir("osc7");
    let mut session = spawn_in(&dir);
    assert_eq!(session.reported_cwd(), None);
    session.write(b"printf '\\033]7;file://somehost/tmp/lumen%%20dir\\007'\n");
    wait_for("the shell's cwd report", || {
        session.poll();
        session.reported_cwd().is_some()
    });
    assert_eq!(session.reported_cwd().as_deref(), Some("/tmp/lumen dir"));
}

#[test]
fn the_shell_directory_is_found_by_pid_and_follows_cd() {
    let first = temp_dir("cwd-a");
    let second = temp_dir("cwd-b");
    let mut session = spawn_in(&first);
    let Some(pid) = session.process_id() else {
        panic!("a running shell has a pid");
    };
    let canonical = |path: &Path| std::fs::canonicalize(path).ok();
    wait_for("the lookup to see the start directory", || {
        process_cwd(pid).and_then(|found| canonical(&found)) == canonical(&first)
    });
    session.write(format!("cd '{}'\n", second.display()).as_bytes());
    wait_for("the lookup to see the new directory", || {
        process_cwd(pid).and_then(|found| canonical(&found)) == canonical(&second)
    });
}

#[test]
fn reset_input_modes_switches_off_mouse_and_alternate_screen_but_keeps_the_text() {
    let dir = temp_dir("reset");
    let mut session = spawn_in(&dir);
    session.write(b"echo KEEP_ME; printf '\\033[?1049h\\033[?1000h\\033[?1006h\\033[?1h'\n");
    wait_for("the modes to be set", || {
        session.poll();
        let modes = session.modes();
        modes.reports_mouse() && modes.alt_screen
    });
    session.reset_input_modes();
    let modes = session.modes();
    assert!(!modes.reports_mouse(), "mouse reporting is off");
    assert!(!modes.alt_screen, "back on the main screen");
    assert!(!modes.app_cursor, "cursor keys are plain again");
    assert!(
        session.lines().join("\n").contains("KEEP_ME"),
        "the main screen text survives"
    );
}

#[test]
fn clear_erases_scrollback_and_screen_then_the_shell_redraws() {
    let dir = temp_dir("clear");
    let mut session = spawn_in(&dir);
    session.write(b"for i in $(seq 1 60); do echo OLDLINE$i; done; echo ALLDONE\n");
    wait_for("the output and its scrollback", || {
        session.poll();
        // Exact line match: the echoed command line also contains "ALLDONE".
        session.history_len() > 0 && session.lines().iter().any(|line| line == "ALLDONE")
    });
    // Wait for the shell's prompt, not just `!foreground_busy`: builtins run with the shell
    // itself in the foreground, so that predicate is false even before the prompt is printed.
    wait_for("an idle prompt", || {
        session.poll();
        session.lines().iter().any(|line| line == PROMPT)
    });
    session.clear();
    wait_for("an empty scrollback and no old output", || {
        session.poll();
        session.history_len() == 0 && !session.lines().join("\n").contains("OLDLINE")
    });
    // The shell still answers.
    session.write(b"echo AFTER_CLEAR\n");
    wait_for("the shell to run a command after the clear", || {
        session.poll();
        session.lines().join("\n").contains("AFTER_CLEAR")
    });
}

#[test]
fn clear_leaves_the_alternate_screen_to_the_program() {
    let dir = temp_dir("clear-alt");
    let mut session = spawn_in(&dir);
    session.write(b"printf '\\033[?1049hFULLSCREEN'\n");
    wait_for("the alternate screen", || {
        session.poll();
        session.modes().alt_screen && session.lines().join("\n").contains("FULLSCREEN")
    });
    session.clear();
    assert!(session.lines().join("\n").contains("FULLSCREEN"));
}
