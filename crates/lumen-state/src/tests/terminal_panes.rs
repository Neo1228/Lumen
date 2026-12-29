//! State tests: terminal panes and their lifecycle.

use std::fs;

use super::support::*;
#[cfg(unix)]
use crate::tabs::*;
#[cfg(unix)]
use lumen_terminal::terminal::TerminalSession;

#[test]
#[cfg(unix)]
fn closing_idle_terminal_tab_stops_the_pty_and_its_children() {
    let (mut state, dir) = fresh_state("term-close-idle");
    state.open_terminal();
    assert!(
        state.terms.term.session.is_some(),
        "no pty: {:?}, status: {}",
        state.terms.terminal_error,
        state.status
    );
    // Start a background job so a leaked child would be visible.
    state.terminal_send(b"sleep 998 &\n");
    state.terminal_send(b"echo BGPID=$!=END\n");
    let mut pid = None;
    wait_for(&mut state, |state| {
        if let Some(lines) = state.terminal_screen().map(|screen| screen.0) {
            for line in lines {
                let num = line.find("BGPID=").and_then(|at| {
                    let rest = &line[at + "BGPID=".len()..];
                    let end = rest
                        .find(|ch: char| !ch.is_ascii_digit())
                        .unwrap_or(rest.len());
                    rest[..end].parse::<u32>().ok()
                });
                if let Some(num) = num {
                    pid = Some(num);
                }
            }
        }
        pid.is_some()
    });
    let Some(pid) = pid else {
        panic!("background pid missing after the wait succeeded");
    };
    assert!(pid_is_alive(pid), "background sleep {pid} is not alive");
    // `echo` output appears before the shell's prompt hook finishes; the tab is idle only
    // once no foreground job owns the PTY again.
    wait_for(&mut state, |state| {
        state
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|session| !session.foreground_busy())
    });
    state.close_tab(TERMINAL_TAB);
    assert!(
        state.terms.term.session.is_none(),
        "closing the tab must drop the PTY (status: {}, busy: {})",
        state.status,
        state
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(TerminalSession::foreground_busy)
    );
    assert!(
        wait_until(|| !pid_is_alive(pid)),
        "background child leaked after tab close"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn closing_busy_terminal_tab_needs_a_second_close() {
    let (mut state, dir) = fresh_state("term-close-busy");
    state.open_terminal();
    assert!(
        state.terms.term.session.is_some(),
        "no pty: {:?}",
        state.terms.terminal_error
    );
    state.terminal_send(b"sleep 997\n");
    assert!(
        wait_until(|| {
            state
                .terms
                .term
                .session
                .as_ref()
                .is_some_and(TerminalSession::foreground_busy)
        }),
        "a foreground sleep must read as busy"
    );
    state.close_tab(TERMINAL_TAB);
    assert!(
        state.terms.term.session.is_some(),
        "busy terminal must survive the first close"
    );
    assert!(state.status.contains("running command"), "{}", state.status);
    state.close_tab(TERMINAL_TAB);
    assert!(
        state.terms.term.session.is_none(),
        "second close stops the process"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dropping_state_stops_the_terminal() {
    let (mut state, dir) = fresh_state("term-drop");
    state.open_terminal();
    assert!(state.terms.term.session.is_some());
    drop(state);
    let _ = fs::remove_dir_all(&dir);
}
