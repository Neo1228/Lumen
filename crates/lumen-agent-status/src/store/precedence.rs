//! Channel rules: hooks, OSC 7501, titles and process presence, and which wins.

use super::*;

pub(super) fn phase_of(
    state: Option<AgentStatusState>,
    outcome: Option<AgentOutcome>,
    session_boundary: bool,
) -> AgentPhase {
    match state {
        Some(AgentStatusState::Blocked | AgentStatusState::Waiting) => AgentPhase::NeedsYou,
        Some(AgentStatusState::Working) => AgentPhase::Working,
        Some(AgentStatusState::Done) => {
            if session_boundary || outcome.is_some_and(AgentOutcome::ended_on_purpose) {
                AgentPhase::Rest
            } else {
                AgentPhase::Done
            }
        }
        None => AgentPhase::Rest,
    }
}

pub(super) fn next_phase(previous: AgentPhase, observed: AgentPhase) -> AgentPhase {
    // Done only follows a turn: a fresh session or idle title rests.
    if observed == AgentPhase::Done && previous == AgentPhase::Rest {
        AgentPhase::Rest
    } else {
        observed
    }
}

pub(super) fn phase_transition(from: AgentPhase, to: AgentPhase) -> Option<StatusTransition> {
    if from == to {
        return None;
    }
    match to {
        AgentPhase::NeedsYou => Some(StatusTransition::NeedsInput),
        AgentPhase::Done => Some(StatusTransition::TurnFinished),
        AgentPhase::Working => {
            if from == AgentPhase::NeedsYou {
                None
            } else {
                Some(StatusTransition::PromptSubmitted)
            }
        }
        AgentPhase::Rest => None,
    }
}

pub(super) fn transition_outcome(
    outcome: Option<AgentOutcome>,
    session_boundary: bool,
) -> Option<StatusTransition> {
    let _ = session_boundary;
    match outcome {
        Some(AgentOutcome::Failure | AgentOutcome::Interruption) => Some(StatusTransition::Errored),
        _ => None,
    }
}

impl AgentStatusStore {
    /// Apply one OSC 7501 event from a pane's terminal stream.
    pub fn apply_program_status(&mut self, pane_key: &str, event: ProgramStatusEvent, now: u64) {
        if pane_key.is_empty() {
            return;
        }
        match event {
            ProgramStatusEvent::Query => {}
            ProgramStatusEvent::PromptStart | ProgramStatusEvent::FullReset => {
                let had_records = self.records.remove(pane_key).is_some();
                let is_osc_row = self
                    .rows
                    .get(pane_key)
                    .is_some_and(|row| row.origin == StatusOrigin::Osc);
                if let Some(row) = self.rows.get_mut(pane_key) {
                    row.program_status = None;
                    row.program_working_since = None;
                }
                if had_records && is_osc_row {
                    self.rows.remove(pane_key);
                    self.removed.push(pane_key.to_owned());
                    self.pending_done.remove(pane_key);
                    self.pending_auth.remove(pane_key);
                }
            }
            ProgramStatusEvent::Report(report) => self.apply_program_report(pane_key, report, now),
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "the OSC projection and hook-precedence rules read as one ordered block"
    )]
    pub(super) fn apply_program_report(
        &mut self,
        pane_key: &str,
        report: ProgramStatusReport,
        now: u64,
    ) {
        if let Some(id) = report.id.as_deref() {
            self.apply_child_report(pane_key, id, &report, now);
            return;
        }
        let records = self.records.entry(pane_key.to_owned()).or_default();
        let previous_root = records.root.clone();
        if report.state == ReportedState::Clear {
            records.root = None;
            if records.children.is_empty() {
                if let Some(row) = self.rows.get_mut(pane_key) {
                    row.program_status = None;
                    row.program_working_since = None;
                }
                if self
                    .rows
                    .get(pane_key)
                    .is_some_and(|row| row.origin == StatusOrigin::Osc)
                {
                    self.rows.remove(pane_key);
                    self.removed.push(pane_key.to_owned());
                }
            }
            return;
        }
        records.root = Some(report.clone());
        let previous_working = previous_root
            .as_ref()
            .is_some_and(|root| root.state == ReportedState::State(ProgramState::Working));
        let now_working = report.state == ReportedState::State(ProgramState::Working);
        let facet = ProgramStatusFacet {
            state: match report.state {
                ReportedState::State(state) => state,
                ReportedState::Clear => ProgramState::Idle,
            },
            kind: report.kind,
            progress: report.progress,
            title: report.title.clone(),
            msg: report.msg.clone(),
            app: report.app.clone(),
            updated_at: now,
        };
        let Some(projected) = project_root(&report, previous_root.as_ref()) else {
            return;
        };
        if let Some(existing) = self.rows.get_mut(pane_key) {
            existing.program_status = Some(facet.clone());
            if now_working && !previous_working {
                existing.program_working_since = Some(now);
            } else if !now_working {
                existing.program_working_since = None;
            }
        }
        let (projected_state, session_boundary, outcome) = projected;
        let previous_phase = self
            .rows
            .get(pane_key)
            .map_or(AgentPhase::Rest, AgentStatusRow::phase);
        let yield_allowed = match self.rows.get(pane_key) {
            None => true,
            Some(row) => {
                if row.origin != StatusOrigin::Hook {
                    true
                } else {
                    let program_working_since = row.program_working_since;
                    hook_yield_ends_at(row, projected_state, program_working_since, now)
                }
            }
        };
        if !yield_allowed {
            return;
        }
        let existing = self.rows.get_mut(pane_key);
        if let Some(row) = existing {
            let same_state = row.payload.state == Some(projected_state);
            let previous_prompt = row.payload.prompt.clone();
            let previous_session = row.payload.provider_session.clone();
            let previous_model = row.payload.model.clone();
            let previous_agent_type = row.payload.agent_type.clone();
            let previous_facet = row.program_status.clone();
            let previous_working_since = row.program_working_since;
            let previous_history = row.state_history.clone();
            let was_app = row
                .program_status
                .as_ref()
                .and_then(|facet| facet.app.clone());
            row.origin = StatusOrigin::Osc;
            row.stale = false;
            row.payload = StatusPayload {
                state: Some(projected_state),
                agent_type: previous_agent_type.or_else(|| {
                    report
                        .app
                        .as_deref()
                        .map(|app| app_agent_type(app).to_owned())
                }),
                prompt: previous_prompt,
                provider_session: previous_session,
                model: previous_model,
                session_boundary,
                outcome,
                ..StatusPayload::default()
            };
            if let Some(app) = report.app.as_deref() {
                row.payload.agent_type = Some(app_agent_type(app).to_owned());
            } else if row.payload.agent_type.is_none() {
                row.payload.agent_type = was_app;
            }
            row.program_status = previous_facet.or(Some(facet));
            row.program_working_since = previous_working_since;
            row.state_history = previous_history;
            if row.payload.agent_type.is_none() {
                row.payload.agent_type = Some("agent".to_owned());
            }
            row.received_at = now;
            row.evidence_observed_at = now;
            if !same_state {
                row.state_started_at = now;
                row.state_history.push((now, projected_state));
            }
            let new_phase = row.phase();
            let observed = next_phase(previous_phase, new_phase);
            let mut transition = phase_transition(previous_phase, observed);
            if new_phase == AgentPhase::Done
                && let Some(outcome_transition) = transition_outcome(outcome, session_boundary)
                && transition == Some(StatusTransition::TurnFinished)
            {
                transition = Some(outcome_transition);
            }
            let state_started_at = row.state_started_at;
            let row_snapshot = row.clone();
            let escalated = self.take_auth_escalation(pane_key, Some(projected_state));
            self.cancel_gates_for(pane_key, Some(projected_state), state_started_at);
            if let Some(transition) = transition {
                self.push_notice(&row_snapshot, transition, outcome);
            } else if let Some(pending) = escalated {
                self.notices.push(pending.notice);
            }
            return;
        }
        self.open_program_row(pane_key, &report, projected, facet, now);
    }

    /// A report about one child of the pane's program.
    fn apply_child_report(
        &mut self,
        pane_key: &str,
        id: &str,
        report: &ProgramStatusReport,
        now: u64,
    ) {
        let child_state = match report.state {
            ReportedState::State(ProgramState::Working) => Some(AgentStatusState::Working),
            ReportedState::State(ProgramState::Blocked) => Some(match report.kind {
                Some(kind) if kind.is_turn_scoped() => AgentStatusState::Waiting,
                _ => AgentStatusState::Blocked,
            }),
            ReportedState::State(ProgramState::Idle) => Some(AgentStatusState::Done),
            ReportedState::Clear => None,
            _ => None,
        };
        let finish = matches!(
            report.state,
            ReportedState::State(ProgramState::Idle | ProgramState::Done | ProgramState::Error)
                | ReportedState::Clear
        );
        self.records
            .entry(pane_key.to_owned())
            .or_default()
            .children
            .insert(id.to_owned(), report.clone());
        if let Some(row) = self.rows.get_mut(pane_key)
            && let Some(state) = child_state
        {
            if finish {
                row.payload.subagents.retain(|child| child.id != id);
            } else if let Some(child) = row
                .payload
                .subagents
                .iter_mut()
                .find(|child| child.id == id)
            {
                child.state = state;
                child.tool_name = report.title.clone();
                child.updated_at = now;
            } else {
                row.payload.subagents.push(SubagentRow {
                    id: id.to_owned(),
                    agent_type: report
                        .app
                        .clone()
                        .map(|app| app_agent_type(&app).to_owned()),
                    state,
                    tool_name: report.title.clone(),
                    updated_at: now,
                });
            }
        }
    }

    fn open_program_row(
        &mut self,
        pane_key: &str,
        report: &ProgramStatusReport,
        (projected_state, session_boundary, outcome): (
            AgentStatusState,
            bool,
            Option<AgentOutcome>,
        ),
        facet: ProgramStatusFacet,
        now: u64,
    ) {
        let now_working = report.state == ReportedState::State(ProgramState::Working);
        // No row yet: an OSC report creates one.
        let mut payload = StatusPayload {
            state: Some(projected_state),
            agent_type: Some(
                report
                    .app
                    .as_deref()
                    .map_or("agent", app_agent_type)
                    .to_owned(),
            ),
            session_boundary,
            outcome,
            ..StatusPayload::default()
        };
        if payload.session_boundary {
            payload.outcome = outcome;
        }
        let mut row =
            AgentStatusRow::new(pane_key, StatusOrigin::Osc, payload, projected_state, now);
        row.program_status = Some(facet);
        if now_working {
            row.program_working_since = Some(now);
        }
        let observed = row.phase();
        let effective = next_phase(AgentPhase::Rest, observed);
        let transition = phase_transition(AgentPhase::Rest, effective);
        let row_snapshot = row.clone();
        self.rows.insert(pane_key.to_owned(), row);
        if let Some(transition) = transition {
            self.push_notice(&row_snapshot, transition, outcome);
        }
    }

    /// Apply a terminal title. Title evidence is the legacy fallback: it only decides a pane no
    /// hook or OSC report owns, or one whose owner has been silent for two minutes and the
    /// title shows activity the row has left.
    pub fn apply_title(
        &mut self,
        pane_key: &str,
        title: &str,
        workspace: Option<&str>,
        now: u64,
    ) -> bool {
        let Some(status) = classify_title(title) else {
            // A shell title while a title-owned row is at rest proves the agent exited.
            if let Some(row) = self.rows.get(pane_key)
                && row.origin == StatusOrigin::Title
                && row.payload.state != Some(AgentStatusState::Working)
            {
                self.rows.remove(pane_key);
                self.removed.push(pane_key.to_owned());
                return true;
            }
            if let Some(row) = self.rows.get_mut(pane_key)
                && row.origin == StatusOrigin::Title
            {
                row.title = Some(title.to_owned());
            }
            return false;
        };
        let new_state = status.state();
        let silent = self.rows.get(pane_key).is_none_or(|row| {
            now.saturating_sub(row.evidence_observed_at)
                >= HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS
        });
        if let Some(row) = self.rows.get_mut(pane_key) {
            let owned = row.origin == StatusOrigin::Hook || row.origin == StatusOrigin::Osc;
            if owned
                && !(silent && row.payload.state != Some(new_state) && status != TitleStatus::Idle)
            {
                if row.title.as_deref() != Some(title) {
                    row.title = Some(title.to_owned());
                }
                return false;
            }
            if row.title.as_deref() == Some(title)
                && row.payload.state == Some(new_state)
                && row.origin == StatusOrigin::Title
            {
                return false;
            }
        }
        let previous_phase = self
            .rows
            .get(pane_key)
            .map_or(AgentPhase::Rest, AgentStatusRow::phase);
        let session_boundary = false;
        let row = match self.rows.get_mut(pane_key) {
            Some(row) => {
                let same =
                    row.payload.state == Some(new_state) && row.origin == StatusOrigin::Title;
                row.origin = StatusOrigin::Title;
                row.stale = false;
                row.title = Some(title.to_owned());
                if workspace.is_some() {
                    row.workspace = workspace.map(str::to_owned);
                }
                row.payload.state = Some(new_state);
                row.payload.session_boundary = session_boundary;
                row.payload.outcome = None;
                row.received_at = now;
                row.evidence_observed_at = now;
                if !same {
                    row.state_started_at = now;
                    row.state_history.push((now, new_state));
                }
                if same {
                    return false;
                }
                row.clone()
            }
            None => {
                let payload = StatusPayload {
                    state: Some(new_state),
                    agent_type: Some("agent".to_owned()),
                    session_boundary,
                    ..StatusPayload::default()
                };
                let mut row =
                    AgentStatusRow::new(pane_key, StatusOrigin::Title, payload, new_state, now);
                row.title = Some(title.to_owned());
                row.workspace = workspace.map(str::to_owned);
                self.rows.insert(pane_key.to_owned(), row.clone());
                row
            }
        };
        let new_phase = row.phase();
        let observed = next_phase(previous_phase, new_phase);
        if let Some(transition) = phase_transition(previous_phase, observed) {
            let outcome = row.payload.outcome;
            self.cancel_gates_for(pane_key, Some(new_state), row.state_started_at);
            self.push_notice(&row, transition, outcome);
        }
        true
    }

    /// Foreground process fallback: record a recognized agent process; a missing process clears
    /// a process/title-owned row after its terminal closed.
    pub fn apply_process(
        &mut self,
        pane_key: &str,
        process: Option<(&str, u32)>,
        workspace: Option<&str>,
        now: u64,
    ) -> bool {
        match process {
            Some((agent, pid)) => {
                if let Some(row) = self.rows.get_mut(pane_key) {
                    let changed = row.agent_process != Some(pid) || row.stale;
                    row.agent_process = Some(pid);
                    row.stale = false;
                    if workspace.is_some() {
                        row.workspace = workspace.map(str::to_owned);
                    }
                    return changed;
                }
                let payload = StatusPayload {
                    state: Some(AgentStatusState::Working),
                    agent_type: Some(agent.to_owned()),
                    ..StatusPayload::default()
                };
                let mut row = AgentStatusRow::new(
                    pane_key,
                    StatusOrigin::Process,
                    payload,
                    AgentStatusState::Working,
                    now,
                );
                row.agent_process = Some(pid);
                row.workspace = workspace.map(str::to_owned);
                self.rows.insert(pane_key.to_owned(), row);
                true
            }
            None => {
                let Some(row) = self.rows.get(pane_key) else {
                    return false;
                };
                if row.origin == StatusOrigin::Process
                    || (row.origin == StatusOrigin::Title
                        && row.payload.state != Some(AgentStatusState::Working))
                {
                    self.rows.remove(pane_key);
                    self.removed.push(pane_key.to_owned());
                    self.records.remove(pane_key);
                    self.pending_done.remove(pane_key);
                    self.pending_auth.remove(pane_key);
                    return true;
                }
                false
            }
        }
    }
}
