//! Shown, split, parked and floating terminals.

use std::path::Path;

use crate::agent_handoff;
use crate::terminal;
use crate::terminal::TerminalState;

/// Shown, split, parked and floating terminals.
pub(crate) struct Terminals {
    pub(crate) terminal_error: Option<String>,
    pub(crate) term: TerminalState,
    /// Terminal state for split panes other than the pane currently synced into `term`.
    pub(crate) term_panes: std::collections::BTreeMap<u32, TerminalState>,
    /// Terminals of the workspaces that are not shown; they keep running.
    pub(crate) parked_terminals: terminal::ParkedTerminals,
    /// A paste into a terminal agent waiting for its Enter.
    pub(crate) handoff: agent_handoff::HandoffState,
    pub(crate) floating: terminal::FloatingTerminalState,
}

impl Terminals {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            terminal_error: None,
            term: TerminalState::default(),
            term_panes: std::collections::BTreeMap::new(),
            parked_terminals: Default::default(),
            handoff: Default::default(),
            floating: terminal::FloatingTerminalState::load(data_dir),
        }
    }
}
