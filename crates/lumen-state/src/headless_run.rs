//! What the agents of a process without a window may do. Opening such a state takes one of
//! these, so a new command cannot start an agent without saying it.

use lumen_provider::Permission;

/// What one run allows its agents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunRights {
    pub permission: Permission,
    /// Nobody can answer a card, so what would ask is refused at once.
    pub unattended: bool,
}

/// Whether a headless process starts agents, and with which rights.
#[derive(Clone, Copy)]
pub enum HeadlessRun<'a> {
    /// It reads or changes stored things only. A turn does not start.
    NoAgent,
    /// The rights for the stored permission. They are for this run and are not stored.
    Agents(&'a dyn Fn(Permission) -> RunRights),
}

impl std::fmt::Debug for HeadlessRun<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoAgent => "NoAgent",
            Self::Agents(_) => "Agents",
        })
    }
}

impl HeadlessRun<'static> {
    /// The stored permission, with somebody there who answers the cards.
    pub const STORED: Self = Self::Agents(&|permission| RunRights {
        permission,
        unattended: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;

    #[test]
    fn a_state_opened_for_no_agent_starts_none() {
        let dir = lumen_common::testutil::temp_dir("headless-run");
        let mut state = State::headless_with_data_dir(dir.join("data"), HeadlessRun::NoAgent);
        state.set_workspace(&dir);
        assert!(!state.send_prompt_text("edit it"));
        assert!(
            state
                .spawn_agent(crate::AgentRole::Worker, "edit it")
                .is_none()
        );
        assert!(!state.busy() && state.active_agents() == 0);
        assert!(state.turn_admission("", None).is_err());

        let state = State::headless_with_data_dir(dir.join("data"), HeadlessRun::STORED);
        assert!(state.turn_admission("", None).is_ok());
    }
}
