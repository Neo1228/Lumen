//! Tick slots of terminals.

use super::*;

pub(super) const TERMINAL_RESTORE: JobSlot = slot(
    "terminal_restore",
    &["TerminalState.restore_job", "TerminalState.snapshot_job"],
    &["poll_terminal_restore", "poll_snapshot_save"],
    Some(restore_pending),
    poll_restore,
    true,
);

pub(super) const TERMINAL_SESSION: JobSlot = slot(
    "terminal_session",
    &["TerminalCwd.job"],
    &[
        "poll_terminal",
        "poll_terminal_session",
        "poll_terminal_cwd",
    ],
    None,
    poll_terminal,
    false,
);

fn poll_restore(state: &mut State) -> bool {
    state.settle_deferred_terminals() | state.poll_terminal_restore()
}

fn restore_pending(state: &State) -> bool {
    state.terms.term.restore_job.is_some() || state.terms.term.snapshot_job.is_some()
}

fn poll_terminal(state: &mut State) -> bool {
    state.poll_terminal()
}
