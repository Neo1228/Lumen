//! Shells outlive a workspace switch and a program launch.

// The tests using these run on Unix only.
#![cfg_attr(
    not(unix),
    allow(unused_imports, dead_code, reason = "not used on this platform")
)]

use super::support::fresh_state;

fn active_pid(state: &crate::State) -> Option<u32> {
    state
        .terms
        .term
        .session
        .as_ref()
        .and_then(lumen_terminal::terminal::TerminalSession::process_id)
}

#[cfg(unix)]
#[test]
fn switching_workspace_keeps_the_shell_of_each_workspace() {
    let (mut state, dir) = fresh_state("park-switch");
    let (a, b) = (dir.join("a"), dir.join("b"));
    for path in [&a, &b] {
        std::fs::create_dir_all(path).expect("workspace dir");
    }
    state.set_workspace(&a);
    state.open_terminal();
    let pid = active_pid(&state);
    assert!(pid.is_some());
    state.set_workspace(&b);
    assert_ne!(active_pid(&state), pid);
    state.set_workspace(&a);
    state.open_terminal();
    assert_eq!(active_pid(&state), pid);
}

#[cfg(unix)]
#[test]
fn launching_a_program_keeps_the_running_shell_in_its_tab() {
    let (mut state, _dir) = fresh_state("park-launch");
    state.open_terminal();
    let pid = active_pid(&state);
    state
        .open_terminal_program("/bin/sh", &[], &[], "tool")
        .expect("program starts");
    assert_eq!(state.terminal_tab_count(), 2);
    assert_ne!(active_pid(&state), pid);
    state.terminal_select_tab(0);
    assert_eq!(active_pid(&state), pid);
    assert!(!state.terms.term.session.as_ref().is_none_or(|s| s.exited));
}
