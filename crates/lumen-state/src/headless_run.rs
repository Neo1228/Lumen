//! Whether a process without a window starts agents. Opening its state takes one of these, so a
//! new command that starts agents has to say so.

/// What a headless process is opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadlessRun {
    /// It reads or changes stored things only. A turn does not start.
    NoAgent,
    /// Its agents run under the stored settings, or under those its command sets next.
    Agents,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;

    #[test]
    fn a_state_opened_for_no_agent_starts_none() {
        let dir = lumen_common::testutil::temp_dir("headless-run");
        let mut state = State::headless(dir.join("data"), HeadlessRun::NoAgent);
        state.set_workspace(&dir);
        assert!(!state.send_prompt_text("edit it"));
        assert!(
            state
                .spawn_agent(crate::AgentRole::Worker, "edit it")
                .is_none()
        );
        assert!(!state.busy() && state.active_agents() == 0);
        assert!(state.turn_admission("", None).is_err());

        let state = State::headless(dir.join("data"), HeadlessRun::Agents);
        assert!(state.turn_admission("", None).is_ok());
    }
}
