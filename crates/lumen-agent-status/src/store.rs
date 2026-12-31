//! Deterministic agent status store: four states per pane, strict channel precedence
//! (`hook > OSC 7501 > title/process`), the 2-minute hook-silence fallback and the done/auth
//! quiet gates. All time comes in as milliseconds, so tests drive it without a clock.

mod rows;
mod screen;
pub use rows::{AgentPhase, AgentStatusRow};
mod precedence;
use precedence::*;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use lumen_core::program_status::{
    BlockedKind, ProgramState, ProgramStatusEvent, ProgramStatusReport, ReportedState,
};

use super::agents::AGENT_HOOKS;
use super::model::{
    AGENT_AUTH_BLOCK_QUIET_MS, AGENT_DONE_QUIET_MS, AgentOutcome, AgentStatusState, DotState,
    HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS, HookUpdate, ProgramStatusFacet, StatusNotice,
    StatusOrigin, StatusPayload, StatusTransition, SubagentRow,
};
use super::title::{TitleStatus, classify_title};

#[derive(Clone, Debug)]
struct PendingNotice {
    due_at: u64,
    state_started_at: u64,
    notice: StatusNotice,
}

/// Program status record set for a pane (root + child records).
#[derive(Clone, Debug, Default)]
struct ProgramRecords {
    root: Option<ProgramStatusReport>,
    children: HashMap<String, ProgramStatusReport>,
}

/// Multi-pane status store.
#[derive(Debug, Default)]
pub struct AgentStatusStore {
    rows: HashMap<String, AgentStatusRow>,
    records: HashMap<String, ProgramRecords>,
    pending_done: HashMap<String, PendingNotice>,
    pending_auth: HashMap<String, PendingNotice>,
    /// Rows a screen rule raised to waiting, with what to put back.
    screen_raised: HashMap<String, screen::Raised>,
    notices: Vec<StatusNotice>,
    removed: Vec<String>,
}

/// Carry identity and prompt across events that omit them.
fn inherit_identity(payload: &mut StatusPayload, row: &AgentStatusRow) {
    let previous = &row.payload;
    if payload.prompt.is_none() {
        payload.prompt.clone_from(&previous.prompt);
    }
    if payload.provider_session.is_none() {
        payload
            .provider_session
            .clone_from(&previous.provider_session);
    }
    if payload.transcript_path.is_none() {
        payload
            .transcript_path
            .clone_from(&previous.transcript_path);
    }
    if payload.model.is_none() {
        payload.model.clone_from(&previous.model);
    }
    if payload.agent_type.is_none() {
        payload.agent_type.clone_from(&previous.agent_type);
    }
    if payload.workspace.is_none() {
        payload.workspace.clone_from(&row.workspace);
    }
}

impl AgentStatusStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rows(&self) -> impl Iterator<Item = &AgentStatusRow> {
        self.rows.values()
    }

    pub fn row(&self, pane_key: &str) -> Option<&AgentStatusRow> {
        self.rows.get(pane_key)
    }

    pub fn upsert_restored(&mut self, mut row: AgentStatusRow) {
        row.stale = true;
        self.rows.insert(row.pane_key.clone(), row);
    }

    pub fn set_workspace(&mut self, pane_key: &str, workspace: &str) {
        if let Some(row) = self.rows.get_mut(pane_key) {
            row.workspace = Some(workspace.to_owned());
        }
    }

    /// Take notices ready to announce.
    pub fn drain_notices(&mut self) -> Vec<StatusNotice> {
        std::mem::take(&mut self.notices)
    }

    /// Panes whose rows were removed since the last call (terminal closed or agent exited).
    pub fn drain_removed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.removed)
    }

    fn push_notice(
        &mut self,
        row: &AgentStatusRow,
        transition: StatusTransition,
        outcome: Option<AgentOutcome>,
    ) {
        let notice = StatusNotice {
            pane_key: row.pane_key.clone(),
            agent_type: row.agent_type().to_owned(),
            transition,
            title: row.payload.prompt.clone().or_else(|| row.title.clone()),
            detail: Some(row.detail()),
            outcome,
        };
        match transition {
            StatusTransition::TurnFinished | StatusTransition::Errored => {
                self.pending_done.insert(
                    row.pane_key.clone(),
                    PendingNotice {
                        due_at: row.received_at.saturating_add(AGENT_DONE_QUIET_MS),
                        state_started_at: row.state_started_at,
                        notice,
                    },
                );
            }
            StatusTransition::NeedsInput => {
                if row.is_transient_auth_block() {
                    self.pending_auth.insert(
                        row.pane_key.clone(),
                        PendingNotice {
                            due_at: row.received_at.saturating_add(AGENT_AUTH_BLOCK_QUIET_MS),
                            state_started_at: row.state_started_at,
                            notice,
                        },
                    );
                } else {
                    self.pending_auth.remove(&row.pane_key);
                    self.notices.push(notice);
                }
            }
            StatusTransition::PromptSubmitted => {}
        }
    }

    fn take_auth_escalation(
        &mut self,
        pane_key: &str,
        new_state: Option<AgentStatusState>,
    ) -> Option<PendingNotice> {
        if !new_state.is_some_and(AgentStatusState::needs_you) {
            return None;
        }
        let pending = self.pending_auth.remove(pane_key)?;
        let still_transient = self
            .rows
            .get(pane_key)
            .is_some_and(AgentStatusRow::is_transient_auth_block);
        if still_transient {
            self.pending_auth.insert(pane_key.to_owned(), pending);
            None
        } else {
            Some(pending)
        }
    }

    fn cancel_gates_for(
        &mut self,
        pane_key: &str,
        new_state: Option<AgentStatusState>,
        state_started_at: u64,
    ) {
        if new_state != Some(AgentStatusState::Done) {
            self.pending_done.remove(pane_key);
        }
        if self
            .pending_done
            .get(pane_key)
            .is_some_and(|pending| pending.state_started_at != state_started_at)
        {
            self.pending_done.remove(pane_key);
        }
        if new_state != Some(AgentStatusState::Blocked) {
            // A non-auth escalation publishes new work immediately; the auth gate only holds a
            // bare blocked:auth spike.
            self.pending_auth.remove(pane_key);
        }
    }

    /// Apply one normalised hook update. Returns the row state after the update.
    #[allow(
        clippy::too_many_lines,
        reason = "the hook transition rules read as one ordered table; extracting helpers hides which field wins"
    )]
    pub fn apply_hook(&mut self, update: HookUpdate, now: u64) -> Option<AgentStatusState> {
        let pane_key = update.pane_key.clone();
        if pane_key.is_empty() {
            return None;
        }
        let previous_phase = self
            .rows
            .get(&pane_key)
            .map_or(AgentPhase::Rest, AgentStatusRow::phase);
        let previous_state = self.rows.get(&pane_key).and_then(AgentStatusRow::state);

        // Plugin/tool hooks after Stop never reopen a finished turn.
        let is_tool_event = matches!(
            update.event_name.as_str(),
            "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "PostToolBatch"
        );
        if is_tool_event
            && !update.opens_turn
            && previous_state == Some(AgentStatusState::Done)
            && self
                .rows
                .get(&pane_key)
                .is_some_and(|row| row.origin == StatusOrigin::Hook)
        {
            return previous_state;
        }

        // ElicitationResult restores the state the elicitation displaced.
        if update.event_name == "ElicitationResult" {
            return self.resume_after_elicitation(&pane_key, now);
        }

        // Roster-only events (subagent start/stop) merge children into the lead row.
        if update.payload.state.is_none() && !update.payload.subagents.is_empty() {
            self.merge_subagents(&pane_key, update, now);
            return self.rows.get(&pane_key).and_then(AgentStatusRow::state);
        }
        let new_state = update.payload.state?;

        if !self.rows.contains_key(&pane_key) {
            return self.open_hook_row(pane_key, update, new_state, now);
        }
        let row = self.rows.get_mut(&pane_key)?;

        // Persist identity and prompt across sparse events.
        let previous_tool = row.payload.tool_name.clone();
        let previous_facet = row.program_status.clone();
        let previous_working_since = row.program_working_since;
        let previous_history = row.state_history.clone();

        let same_state = row.payload.state == Some(new_state);
        let entering_wait = new_state == AgentStatusState::Waiting
            && !matches!(
                row.payload.state,
                Some(AgentStatusState::Waiting | AgentStatusState::Blocked)
            );
        let mut payload = update.payload;
        inherit_identity(&mut payload, row);
        let is_post_tool = matches!(
            update.event_name.as_str(),
            "PostToolUse" | "PostToolUseFailure" | "PostToolBatch" | "AfterTool"
        );
        if is_post_tool {
            payload.tool_name = None;
            payload.tool_input = None;
        } else if payload.tool_name.is_none() {
            payload.tool_name = previous_tool;
        }
        if update.event_name == "UserPromptSubmit" {
            payload.tool_name = None;
            payload.tool_input = None;
        }
        // A tool hook that arrives after a turn ended must not reopen it (plugin calls).
        let plugin_after_stop = is_post_tool
            && !update.opens_turn
            && row.payload.state == Some(AgentStatusState::Done)
            && row.origin == StatusOrigin::Hook;
        if plugin_after_stop {
            payload.state = row.payload.state;
        }

        row.origin = StatusOrigin::Hook;
        row.stale = false;
        if payload.workspace.is_some() {
            row.workspace = payload.workspace.clone();
        }
        row.payload = payload;
        row.payload.state = Some(new_state);
        row.program_status = previous_facet;
        row.program_working_since = previous_working_since;
        row.state_history = previous_history;
        row.received_at = now;
        row.evidence_observed_at = now;
        if entering_wait {
            row.state_before_wait = row.state_history.last().map(|(_, state)| *state);
        }
        if !same_state {
            row.state_started_at = now;
            row.state_history.push((now, new_state));
        }
        if update.turn_boundary {
            row.turn_open = false;
        }
        if update.opens_turn {
            row.turn_open = true;
        }
        if new_state == AgentStatusState::Done
            && row.payload.session_boundary
            && update.event_name == "SessionStart"
        {
            row.turn_open = false;
        }
        let new_phase = row.phase();
        let observed = next_phase(previous_phase, new_phase);
        let mut transition = phase_transition(previous_phase, observed);
        if new_phase == AgentPhase::Done
            && let Some(outcome_transition) =
                transition_outcome(row.payload.outcome, row.payload.session_boundary)
            && transition == Some(StatusTransition::TurnFinished)
        {
            transition = Some(outcome_transition);
        }
        let outcome = row.payload.outcome;
        let pane = pane_key.clone();
        let state_started_at = row.state_started_at;
        let row_snapshot = row.clone();
        self.cancel_gates_for(&pane, Some(new_state), state_started_at);
        if same_state && transition.is_none() {
            return Some(new_state);
        }
        if let Some(transition) = transition {
            self.push_notice(&row_snapshot, transition, outcome);
        }
        Some(new_state)
    }

    /// `ElicitationResult` restores the state the elicitation displaced.
    fn resume_after_elicitation(&mut self, pane_key: &str, now: u64) -> Option<AgentStatusState> {
        let row = self.rows.get_mut(pane_key)?;
        if row.payload.state != Some(AgentStatusState::Waiting) {
            return row.payload.state;
        }
        let restored = row
            .state_before_wait
            .take()
            .unwrap_or(AgentStatusState::Working);
        row.payload.state = Some(restored);
        row.payload.session_boundary = false;
        row.payload.outcome = None;
        row.state_started_at = now;
        row.received_at = now;
        row.evidence_observed_at = now;
        row.state_history.push((now, restored));
        Some(restored)
    }

    /// The first state event of a pane creates its row.
    fn open_hook_row(
        &mut self,
        pane_key: String,
        update: HookUpdate,
        new_state: AgentStatusState,
        now: u64,
    ) -> Option<AgentStatusState> {
        let mut row = AgentStatusRow::new(
            &pane_key,
            StatusOrigin::Hook,
            update.payload.clone(),
            new_state,
            now,
        );
        row.workspace = update.payload.workspace.clone();
        self.rows.insert(pane_key.clone(), row);
        let row = self.rows.get_mut(&pane_key)?;
        row.turn_open = update.opens_turn;
        let phase = row.phase();
        let observed = next_phase(AgentPhase::Rest, phase);
        let transition = phase_transition(AgentPhase::Rest, observed).and_then(|t| {
            if new_state == AgentStatusState::Done {
                transition_outcome(row.payload.outcome, row.payload.session_boundary).or(Some(t))
            } else {
                Some(t)
            }
        });
        if let Some(transition) = transition {
            let outcome = row.payload.outcome;
            let row = self.rows.get(&pane_key).cloned()?;
            self.push_notice(&row, transition, outcome);
        }
        Some(new_state)
    }

    fn merge_subagents(&mut self, pane_key: &str, update: HookUpdate, now: u64) {
        let Some(row) = self.rows.get_mut(pane_key) else {
            let mut payload = update.payload.clone();
            payload.state = Some(AgentStatusState::Working);
            payload.session_boundary = false;
            let mut row = AgentStatusRow::new(
                pane_key,
                StatusOrigin::Hook,
                payload,
                AgentStatusState::Working,
                now,
            );
            row.subagents_merge(&update.payload.subagents);
            self.rows.insert(pane_key.to_owned(), row);
            return;
        };
        row.received_at = now;
        row.evidence_observed_at = now;
        row.subagents_merge(&update.payload.subagents);
    }

    /// Set the pane's workspace path (terminal cwd report or launch directory).
    pub fn set_pane_workspace(&mut self, pane_key: &str, workspace: &str) -> bool {
        let Some(row) = self.rows.get_mut(pane_key) else {
            return false;
        };
        if row.workspace.as_deref() == Some(workspace) {
            return false;
        }
        row.workspace = Some(workspace.to_owned());
        true
    }

    /// A terminal pane closed or its shell exited: drop its row and records.
    pub fn clear_pane(&mut self, pane_key: &str) -> bool {
        self.records.remove(pane_key);
        self.pending_done.remove(pane_key);
        self.pending_auth.remove(pane_key);
        let removed = self.rows.remove(pane_key).is_some();
        if removed {
            self.removed.push(pane_key.to_owned());
        }
        removed
    }

    /// Advance the quiet gates to `now` and publish any notice whose delay elapsed.
    pub fn tick(&mut self, now: u64) {
        let due_done: Vec<String> = self
            .pending_done
            .iter()
            .filter(|(_, pending)| now >= pending.due_at)
            .map(|(key, _)| key.clone())
            .collect();
        for key in due_done {
            let Some(pending) = self.pending_done.remove(&key) else {
                continue;
            };
            let current_ok = self.rows.get(&key).is_some_and(|row| {
                row.payload.state == Some(AgentStatusState::Done)
                    && row.state_started_at == pending.state_started_at
                    && !row
                        .payload
                        .outcome
                        .is_some_and(AgentOutcome::ended_on_purpose)
            });
            if current_ok {
                self.notices.push(pending.notice);
            }
        }
        let due_auth: Vec<String> = self
            .pending_auth
            .iter()
            .filter(|(_, pending)| now >= pending.due_at)
            .map(|(key, _)| key.clone())
            .collect();
        for key in due_auth {
            let Some(pending) = self.pending_auth.remove(&key) else {
                continue;
            };
            let current = self.rows.get(&key);
            let still_auth = current.is_some_and(|row| {
                row.is_transient_auth_block() && row.state_started_at == pending.state_started_at
            });
            if still_auth
                || current.is_some_and(|row| row.payload.state == Some(AgentStatusState::Waiting))
            {
                self.notices.push(pending.notice);
            }
        }
    }

    /// Serialisable snapshot for `last-status.json`.
    pub fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        #[derive(Serialize)]
        struct Saved<'a> {
            version: u32,
            rows: Vec<&'a AgentStatusRow>,
        }
        let mut rows: Vec<&AgentStatusRow> = self.rows.values().collect();
        rows.sort_by_key(|row| row.pane_key.clone());
        rows.truncate(64);
        let text =
            serde_json::to_string(&Saved { version: 1, rows }).map_err(|err| err.to_string())?;
        if text.len() > 128 * 1024 {
            return Err("agent status snapshot exceeds 128 KiB".to_owned());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
            set_owner_only_dir(parent);
        }
        lumen_core::fsutil::write_atomic(path, text).map_err(|err| err.to_string())?;
        set_owner_only_file(path);
        Ok(())
    }

    /// Load `last-status.json`; every restored row starts stale and is swept when its pane is gone.
    pub fn load_from(path: &std::path::Path) -> Vec<AgentStatusRow> {
        #[derive(Deserialize)]
        struct Saved {
            #[serde(default)]
            version: u32,
            #[serde(default)]
            rows: Vec<AgentStatusRow>,
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        if text.len() > 128 * 1024 {
            return Vec::new();
        }
        let Ok(mut saved) = serde_json::from_str::<Saved>(&text) else {
            return Vec::new();
        };
        if saved.version != 1 {
            return Vec::new();
        }
        for row in &mut saved.rows {
            row.stale = true;
        }
        saved.rows.truncate(64);
        saved.rows
    }
}

/// `app` ids whose Lumen agent id differs.
pub fn app_agent_type(app: &str) -> &str {
    AGENT_HOOKS
        .iter()
        .find(|row| row.app_ids.contains(&app))
        .map_or(app, |row| row.id)
}

/// Project an OSC 7501 root report onto the row payload.
fn project_root(
    report: &ProgramStatusReport,
    previous: Option<&ProgramStatusReport>,
) -> Option<(AgentStatusState, bool, Option<AgentOutcome>)> {
    let previous_state = previous.map(|root| root.state);
    match report.state {
        ReportedState::State(ProgramState::Working) => {
            Some((AgentStatusState::Working, false, None))
        }
        ReportedState::State(ProgramState::Blocked) => {
            let state = match report.kind {
                Some(kind) if kind.is_turn_scoped() => AgentStatusState::Waiting,
                _ => AgentStatusState::Blocked,
            };
            Some((state, false, None))
        }
        ReportedState::State(ProgramState::Done) => {
            Some((AgentStatusState::Done, false, Some(AgentOutcome::Success)))
        }
        ReportedState::State(ProgramState::Error) => {
            Some((AgentStatusState::Done, false, Some(AgentOutcome::Failure)))
        }
        ReportedState::State(ProgramState::Idle) => {
            if previous_state == Some(ReportedState::State(ProgramState::Done)) {
                return None;
            }
            if report
                .app
                .as_deref()
                .is_some_and(crate::agents::idle_means_done)
            {
                Some((AgentStatusState::Done, false, None))
            } else {
                Some((AgentStatusState::Done, true, None))
            }
        }
        ReportedState::Clear => None,
    }
}

/// When an OSC 7501 state may take over a hook-owned row: the hook must be silent for two
/// minutes on a state the program has left, and a settled turn only yields to work begun after it.
fn hook_yield_ends_at(
    row: &AgentStatusRow,
    projected_state: AgentStatusState,
    program_working_since: Option<u64>,
    now: u64,
) -> bool {
    if row.origin != StatusOrigin::Hook {
        return true;
    }
    let Some(previous_state) = row.payload.state else {
        return true;
    };
    if previous_state == projected_state {
        return false;
    }
    let silence_end = row
        .received_at
        .saturating_add(HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS);
    if previous_state == AgentStatusState::Done {
        if matches!(
            projected_state,
            AgentStatusState::Waiting | AgentStatusState::Working
        ) {
            let done_at = row.evidence_observed_at;
            match program_working_since {
                Some(since) if since > done_at => {
                    if projected_state == AgentStatusState::Waiting {
                        return true;
                    }
                    return now >= silence_end;
                }
                _ => return false,
            }
        }
        return false;
    }
    if matches!(
        previous_state,
        AgentStatusState::Waiting | AgentStatusState::Blocked
    ) && projected_state == AgentStatusState::Working
        && program_working_since.is_some_and(|since| since <= row.received_at)
    {
        return false;
    }
    now >= silence_end
}

fn set_owner_only_file(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn set_owner_only_dir(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = path;
}
