//! Tick slots of agents, orchestration and automations.

use super::*;

pub(super) const AUTOMATION_JOB: JobSlot = slot(
    "automation_job",
    &["AutomationState.automation_job"],
    &["poll_automation_job", "poll_automation_precheck"],
    Some(automation_pending),
    State::poll_automation_job,
    true,
);

pub(super) const AUTOMATIONS: JobSlot = slot(
    "automations",
    &[],
    &["poll_automations"],
    None,
    poll_automations,
    false,
);

pub(super) const AGENTS: JobSlot = slot(
    "agents",
    &["AgentRun.rx"],
    &["poll_agents"],
    None,
    State::poll_agents,
    false,
);

pub(super) const AGENT_LAUNCH: JobSlot = slot(
    "agent_launch",
    &[
        "AgentLaunchState.detect_job",
        "AgentLaunchState.sessions_job",
        "HibernateState.scan",
        "MaintainState.release_job",
        "RegistryState.job",
    ],
    &[
        "poll_agent_launch",
        "poll_agent_track",
        "poll_post_start",
        "poll_agent_hibernation",
        "poll_agent_maintain",
        "poll_release_job",
        "poll_command_run",
        "poll_agent_registry",
    ],
    Some(State::agent_launch_pending),
    State::poll_agent_launch,
    true,
);

pub(super) const AGENT_LIMITS: JobSlot = slot(
    "agent_limits",
    &["AgentHistoryState.limits_job"],
    &[],
    Some(State::agent_limits_refreshing),
    State::agent_limits_tick,
    false,
);

pub(super) const AGENT_HISTORY: JobSlot = slot(
    "agent_history",
    &["AgentHistoryState.scan", "AgentHistoryState.search"],
    &["poll_agent_history"],
    Some(State::agent_history_busy),
    State::poll_agent_history,
    true,
);

pub(super) const ORCHESTRATION_RUNS: JobSlot = slot(
    "orchestration_runs",
    &["ResultsUi.preview_job"],
    &["poll_orchestration"],
    Some(State::orchestration_pending),
    State::poll_orchestration,
    false,
);

pub(super) const AGENT_STATUS: JobSlot = slot(
    "agent_status",
    &["AgentStatusTracker.presence_job"],
    &["poll_screen"],
    None,
    State::agent_status_tick,
    false,
);

fn automation_pending(state: &State) -> bool {
    state.automation.automation_job.is_some() || !state.automation.automation_inflight.is_empty()
}

fn poll_automations(state: &mut State) -> bool {
    !state.host.scene_fixed && state.host.external.enabled && state.poll_automations()
}
