//! Reading a pane's screen for a dialog its agent's hooks did not report.

use lumen_agent_status::screen_awaits_answer;
use lumen_terminal::terminal::TerminalSession;

use super::AgentStatusTracker;
use crate::State;

impl AgentStatusTracker {
    /// Apply the screen rules to the pane `pane_key` shown by `session`. The
    /// screen is read again only after output; the verdict is applied every
    /// time, since a quiet hook lets it count later.
    pub(crate) fn poll_screen(
        &mut self,
        pane_key: &str,
        session: &TerminalSession,
        now: u64,
    ) -> bool {
        let Some(agent) = self.store.row(pane_key).map(|row| row.agent_type()) else {
            return false;
        };
        let last = self.screens.get(pane_key).copied();
        let waiting = match session.screen_text_since(last.map_or(0, |(seen, _)| seen)) {
            Some((revision, text)) => {
                let waiting = screen_awaits_answer(agent, &text);
                self.screens
                    .insert(pane_key.to_owned(), (revision, waiting));
                waiting
            }
            None => last.is_some_and(|(_, waiting)| waiting),
        };
        self.store.apply_screen(pane_key, waiting, now)
    }
}

impl State {
    /// The screen rules for every terminal on show: the focused one and the
    /// split panes beside it.
    pub(super) fn agent_status_poll_screens(&mut self, pane_key: &str, now: u64) -> bool {
        let status = &mut self.fleet.agent_status;
        let mut changed = false;
        if let Some(session) = self.terms.term.session.as_ref() {
            changed |= status.poll_screen(pane_key, session, now);
        }
        for pane in self.terms.term_panes.values() {
            let Some(session) = pane.session.as_ref() else {
                continue;
            };
            let key = pane.agent.as_ref().map_or_else(
                || format!("pane:{}", pane.group),
                |agent| agent.pane_key.clone(),
            );
            changed |= status.poll_screen(&key, session, now);
        }
        changed
    }
}
