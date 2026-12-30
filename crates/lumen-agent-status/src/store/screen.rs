//! Applying a screen rule's verdict to a pane's row.

use super::*;

/// Hooks and OSC reports come first: a screen only counts once they have been
/// quiet this long.
const REPORT_QUIET_MS: u64 = 3_000;

/// What a row said before a screen raised it.
#[derive(Debug)]
pub(super) struct Raised {
    previous: Option<AgentStatusState>,
    at: u64,
}

impl AgentStatusStore {
    /// `waiting`: the screen of `pane_key` shows a dialog. Raises an existing row
    /// to waiting and puts it back once the dialog is gone. True when it changed.
    pub fn apply_screen(&mut self, pane_key: &str, waiting: bool, now: u64) -> bool {
        let Some(row) = self.rows.get_mut(pane_key) else {
            self.screen_raised.remove(pane_key);
            return false;
        };
        if !waiting {
            let Some(raised) = self.screen_raised.remove(pane_key) else {
                return false;
            };
            // A report since then already says what the pane does now.
            if row.evidence_observed_at != raised.at {
                return false;
            }
            row.payload.state = raised.previous;
            row.state_started_at = now;
            return true;
        }
        let reported = matches!(row.origin, StatusOrigin::Hook | StatusOrigin::Osc)
            && now.saturating_sub(row.evidence_observed_at) < REPORT_QUIET_MS;
        if reported
            || matches!(
                row.payload.state,
                Some(AgentStatusState::Waiting | AgentStatusState::Blocked)
            )
        {
            return false;
        }
        let previous_phase = row.phase();
        self.screen_raised.insert(
            pane_key.to_owned(),
            Raised {
                previous: row.payload.state,
                at: row.evidence_observed_at,
            },
        );
        row.payload.state = Some(AgentStatusState::Waiting);
        row.state_started_at = now;
        row.received_at = now;
        row.state_history.push((now, AgentStatusState::Waiting));
        let observed = next_phase(previous_phase, row.phase());
        let snapshot = row.clone();
        if let Some(transition) = phase_transition(previous_phase, observed) {
            self.push_notice(&snapshot, transition, None);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_raises_a_quiet_row_and_puts_it_back() {
        let mut store = AgentStatusStore::new();
        assert!(!store.apply_screen("p", true, 0), "no agent known there");
        store.apply_process("p", Some(("codex", 7)), None, 100);
        assert!(store.apply_screen("p", true, 200));
        assert_eq!(
            store.row("p").and_then(AgentStatusRow::state),
            Some(AgentStatusState::Waiting)
        );
        assert_eq!(store.drain_notices().len(), 1);
        assert!(!store.apply_screen("p", true, 300), "announced once");
        assert!(store.apply_screen("p", false, 400));
        assert_eq!(
            store.row("p").and_then(AgentStatusRow::state),
            Some(AgentStatusState::Working)
        );
    }
}
