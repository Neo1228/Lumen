//! Applies the catalog's key quirks to the terminal tab's input.
//!
//! The agent a tab runs is known from its launch record, or, for an agent started by hand in a
//! shell, from the status feed's row for the pane.

use lumen_terminal::terminal::{AgentKeys, KeyHost};

use crate::State;

impl State {
    /// The key encodings of the agent in the shown terminal tab (none for a plain shell).
    pub(crate) fn active_agent_keys(&self) -> AgentKeys {
        let id = self
            .terms
            .term
            .agent
            .as_ref()
            .filter(|agent| agent.sleeping.is_none())
            .map(|agent| agent.agent)
            .or_else(|| {
                self.fleet
                    .agent_status
                    .store
                    .row(&self.terminal_pane_key())
                    .and_then(|row| lumen_agents::spec(row.payload.agent_type.as_deref()?))
                    .map(|spec| spec.id)
            });
        id.and_then(lumen_agents::spec)
            .map_or(AgentKeys::NONE, |spec| keys_of(spec.keys))
    }

    /// Where the shown terminal runs.
    pub(crate) fn terminal_key_host(&self) -> KeyHost {
        KeyHost {
            windows: cfg!(windows),
        }
    }
}

/// The terminal crate's record for a catalog quirk set.
pub(crate) fn keys_of(keys: lumen_agents::KeyQuirks) -> AgentKeys {
    AgentKeys {
        agent: true,
        ctrl_enter_csi_u: keys.ctrl_enter_csi_u,
        ctrl_delete_esc_d: keys.ctrl_delete_esc_d,
        cmd_arrow_ctrl_a_e: keys.cmd_arrow_ctrl_a_e,
        windows_shift_enter_csi_u: keys.windows_shift_enter_csi_u,
    }
}
