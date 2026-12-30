//! Tick slots of git, the workspace and its panels.

use super::*;

pub(super) const AGENT_HANDOFF: JobSlot =
    // The Enter that follows a message pasted into a terminal agent.
    slot(
        "agent_handoff",
        &[],
        &["poll_agent_handoff"],
        Some(handoff_pending),
        poll_handoff,
        false,
    );

pub(super) const WORKSPACE_REVEAL: JobSlot = slot(
    "workspace_reveal",
    &[],
    &["poll_workspace_reveal"],
    None,
    poll_workspace_reveal,
    false,
);

pub(super) const NOTES: JobSlot = slot("notes", &[], &["poll_notes"], None, poll_notes, false);

pub(super) const TASKS: JobSlot = slot(
    "tasks",
    &[],
    &["poll_tasks"],
    Some(tasks_pending),
    poll_tasks,
    true,
);

pub(super) const WORKSPACE_INFO: JobSlot = slot(
    "workspace_info",
    &["WorkspaceInfo.branch_job", "WorkspaceInfo.host_job"],
    &["poll_workspace_info"],
    Some(workspace_info_pending),
    poll_workspace_info,
    true,
);

pub(super) const SCM: JobSlot = slot(
    "scm",
    &[
        "ScmState.refresh",
        "ScmState.refs_job",
        "RefreshJob.job",
        "RefsJob.job",
        "ScmDepth.jobs",
        "DepthJob.job",
    ],
    &["poll_scm", "poll_depth"],
    Some(scm_pending),
    poll_scm,
    false,
);

pub(super) const DIFF: JobSlot = slot(
    "diff",
    &[
        "DiffView.job",
        "DiffJob.job",
        "ConflictView.job",
        "ConflictJob.job",
    ],
    &[
        "poll_diff",
        "poll_diff_wrap",
        "poll_diff_job",
        "poll_conflict_job",
    ],
    Some(diff_pending),
    poll_diff,
    true,
);

pub(super) const NOTES_SAVE: JobSlot = slot(
    "notes_save",
    &["ReviewNotes.save"],
    &["poll_notes_save"],
    Some(notes_save_pending),
    poll_notes_save,
    true,
);

pub(super) const NAV: JobSlot = slot(
    "nav",
    &[
        "CreateState.branches_job",
        "CreateState.link_job",
        "CreateState.run",
        "CreateState.tracker_job",
        "CreateRun.job",
        "ListState.job",
        "PortsState.job",
        "PrCache.job",
        "RemoveRun.job",
        "CloneRun.job",
        "TaskState.job",
        "BlameState.running",
    ],
    &[
        "poll_nav",
        "poll_create",
        "poll_cleanup",
        "poll_add_repo",
        "poll_task_group",
        "poll_setup_guide",
        "poll_workspace_list",
        "poll_ports",
        "poll_blame",
        "poll_prs",
    ],
    Some(nav_pending),
    poll_nav,
    // The workspace, ports and PR scans it starts cannot change a headless frame and may
    // outlast the settle budget in a checkout with many worktrees; the tick still polls them.
    false,
);

fn poll_handoff(state: &mut State) -> bool {
    state.poll_agent_handoff()
}

fn handoff_pending(state: &State) -> bool {
    state.handoff_pending()
}

fn poll_workspace_reveal(state: &mut State) -> bool {
    state.poll_workspace_reveal()
}

fn poll_notes(state: &mut State) -> bool {
    state.poll_notes()
}

fn poll_tasks(state: &mut State) -> bool {
    state.poll_tasks()
}

fn tasks_pending(state: &State) -> bool {
    !state.host.tasks.is_empty()
}

fn poll_workspace_info(state: &mut State) -> bool {
    state.poll_workspace_info()
}

fn workspace_info_pending(state: &State) -> bool {
    state.info_jobs_pending()
}

fn poll_scm(state: &mut State) -> bool {
    state.poll_scm()
}

fn scm_pending(state: &State) -> bool {
    state.scm_pending()
}

fn poll_diff(state: &mut State) -> bool {
    state.poll_diff()
}

fn diff_pending(state: &State) -> bool {
    state
        .scm
        .diff
        .as_ref()
        .is_some_and(|diff| diff.job.is_some())
        || state
            .scm
            .conflict
            .as_ref()
            .is_some_and(|view| view.job.is_some())
}

fn poll_notes_save(state: &mut State) -> bool {
    state.poll_notes_save()
}

fn notes_save_pending(state: &State) -> bool {
    state.notes_save_pending()
}

fn poll_nav(state: &mut State) -> bool {
    state.poll_nav()
}

fn nav_pending(state: &State) -> bool {
    state.nav_pending()
}
