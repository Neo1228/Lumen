//! One row per agent inside a dashboard card: who it is, what it is doing, which model, how long
//! ago it changed, with open and stop actions that act on that agent.

use crate::workspaces::list::mark_rank;
use std::path::{Path, PathBuf};

use lumen_core::tabs::TabKind;
use lumen_core::timeutil::now_secs;

use crate::agents::RunState;
use crate::terminal::FLOATING_GROUP;
use crate::util::shorten;
use crate::workspaces::cleanup::age_label;
use crate::workspaces::{AgentMark, AgentMarkState};
use crate::{State, StatusMessage};
use lumen_agent_status::{AgentStatusRow, DotState};
use lumen_core::dock::PRIMARY_GROUP;

/// Rows a card lists before it folds the rest into "+N more".
pub const DASHBOARD_AGENT_ROWS_SHOWN: usize = 3;

/// Characters of the step preview kept per row.
const PREVIEW_CHARS: usize = 120;

/// Marks a toast or inbox target as a terminal pane, not a chat session id.
const PANE_TARGET: &str = "pane\u{1f}";

/// The target a notification from a terminal agent carries.
pub(crate) fn pane_target(workspace: &str, pane_key: &str) -> String {
    format!("{PANE_TARGET}{workspace}\u{1f}{pane_key}")
}

/// `(workspace, pane_key)` when `target` names a terminal pane.
pub(crate) fn parse_pane_target(target: &str) -> Option<(&str, &str)> {
    target.strip_prefix(PANE_TARGET)?.split_once('\u{1f}')
}

/// One agent of a workspace card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardAgentRow {
    /// Stable key of the row inside its card (`run:<id>`, `pane:<key>`, `mark:<glyph>:<n>`).
    pub key: String,
    /// Workspace path of the card the row belongs to.
    pub workspace: String,
    /// `lumen` for the built-in agent, else the CLI id the glyph is chosen from.
    pub glyph: String,
    pub name: String,
    pub state: AgentMarkState,
    /// The tool step it is running, or its last message.
    pub preview: String,
    pub model: String,
    /// How long ago its state changed (`4m`), empty when unknown.
    pub since: String,
    /// Built-in agent run id, for the stop and worker-sheet actions.
    pub run_id: Option<u32>,
    /// Terminal pane of an external agent, for open and interrupt.
    pub pane_key: Option<String>,
    /// Subagents and background tasks it holds open.
    pub children: usize,
    /// Agents folded into this row when only the card's marks are known.
    pub count: usize,
}

/// The display name of a provider id an agent reported as its type.
fn provider_brand(id: &str) -> String {
    match id {
        "google" => "Google".to_owned(),
        "openrouter" => "OpenRouter".to_owned(),
        other => {
            let label = lumen_provider::provider_traits(other).label;
            if label.is_empty() { other } else { label }.to_owned()
        }
    }
}

impl State {
    fn agent_display_name(&self, glyph: &str) -> String {
        if glyph == "lumen" {
            return "Lumen".to_owned();
        }
        self.agent_cli(glyph)
            .map_or_else(|| provider_brand(glyph), |row| row.name.to_owned())
    }

    fn status_row_agent(
        &self,
        workspace: &str,
        row: &AgentStatusRow,
        now: u64,
    ) -> Option<DashboardAgentRow> {
        let state = match row.dot_state()? {
            DotState::NeedsYou => AgentMarkState::Waiting,
            DotState::Working => AgentMarkState::Working,
            DotState::Failed => AgentMarkState::Failed,
            DotState::Done => AgentMarkState::Done,
        };
        let payload = &row.payload;
        let step = payload
            .tool_name
            .as_deref()
            .filter(|tool| !tool.is_empty())
            .map(|tool| {
                match payload
                    .tool_input
                    .as_deref()
                    .filter(|input| !input.is_empty())
                {
                    Some(input) => format!("{tool} {input}"),
                    None => tool.to_owned(),
                }
            });
        let last = payload
            .last_assistant_message
            .as_deref()
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let preview = match state {
            AgentMarkState::Working => step.or(last),
            _ => last.or(step),
        }
        .unwrap_or_else(|| row.detail());
        let glyph = row.agent_type().to_owned();
        Some(DashboardAgentRow {
            key: format!("pane:{}", row.pane_key),
            workspace: workspace.to_owned(),
            name: self.agent_display_name(&glyph),
            glyph,
            state,
            preview: shorten(preview.trim(), PREVIEW_CHARS),
            model: payload.model.clone().unwrap_or_default(),
            since: age_label(now, row.state_started_at / 1000),
            run_id: None,
            pane_key: Some(row.pane_key.clone()),
            children: payload
                .subagents
                .iter()
                .filter(|child| child.state != lumen_agent_status::AgentStatusState::Done)
                .count()
                + payload.background_tasks,
            count: 1,
        })
    }

    /// The agents of the workspace at `path`: its built-in subagent runs, the external agents the
    /// status store tracks, and one folded row for any mark of the card that none of them explain.
    pub(crate) fn dashboard_agent_rows(
        &self,
        path: &str,
        marks: &[AgentMark],
    ) -> Vec<DashboardAgentRow> {
        let now = now_secs();
        let mut rows: Vec<DashboardAgentRow> = Vec::new();
        for run in &self.fleet.agents {
            if self.fleet.folder_of(run.id).map(PathBuf::as_path) != Some(Path::new(path)) {
                continue;
            }
            let state = match run.status {
                RunState::Running if self.agent_run_waiting(run.id) => AgentMarkState::Waiting,
                RunState::Running => AgentMarkState::Working,
                RunState::Done => AgentMarkState::Done,
                RunState::Failed => AgentMarkState::Failed,
                RunState::Cancelled => continue,
            };
            rows.push(DashboardAgentRow {
                key: format!("run:{}", run.id),
                workspace: path.to_owned(),
                glyph: "lumen".to_owned(),
                name: run.title.clone(),
                state,
                preview: shorten(run.detail.trim(), PREVIEW_CHARS),
                model: String::new(),
                since: age_label(u64::from(run.elapsed()), 0),
                run_id: Some(run.id),
                pane_key: None,
                children: 0,
                count: 1,
            });
        }
        for row in self.agent_status_rows_for_workspace(path) {
            if let Some(agent) = self.status_row_agent(path, row, now) {
                rows.push(agent);
            }
        }
        // Marks the rows above do not explain (the open chat, a CLI the store has no row for).
        for mark in marks {
            let explained = rows
                .iter()
                .filter(|row| row.glyph == mark.glyph && row.state == mark.state)
                .map(|row| row.count)
                .sum::<usize>();
            let rest = mark.count.saturating_sub(explained);
            if rest == 0 {
                continue;
            }
            rows.push(DashboardAgentRow {
                key: format!("mark:{}:{}", mark.glyph, mark_rank(mark.state)),
                workspace: path.to_owned(),
                glyph: mark.glyph.clone(),
                name: self.agent_display_name(&mark.glyph),
                state: mark.state,
                preview: String::new(),
                model: String::new(),
                since: String::new(),
                run_id: None,
                pane_key: None,
                children: 0,
                count: rest,
            });
        }
        rows.sort_by_key(|row| mark_rank(row.state));
        rows
    }

    /// Open the workspace of an agent row and bring that agent forward: a built-in run opens its
    /// worker sheet, a terminal agent focuses its pane, a chat mark opens the chat.
    pub fn dashboard_open_agent(&mut self, path: &str, row: &DashboardAgentRow) -> bool {
        if !self.dashboard_open(path) {
            return false;
        }
        if let Some(id) = row.run_id {
            self.open_worker_sheet(id);
        } else if let Some(key) = &row.pane_key {
            return self.focus_agent_pane(path, key);
        } else if row.glyph == self.models.provider {
            self.select_center_chat();
        } else if self.layout.bench.contains(&TabKind::Terminal) {
            self.select_tab_kind(TabKind::Terminal);
            self.focus_terminal();
        }
        true
    }

    /// Stop the built-in agent run behind a row. False for rows that are not a running built-in run.
    pub fn dashboard_stop_agent(&mut self, run_id: u32) -> bool {
        self.cancel_agent(run_id)
    }

    /// Show the pane of a terminal agent and send it Ctrl+C.
    pub fn dashboard_interrupt_agent(&mut self, path: &str, pane_key: &str) -> bool {
        if !self.focus_agent_pane(path, pane_key) {
            return false;
        }
        self.terminal_send(b"\x03");
        true
    }

    /// Switch to `workspace` and select the terminal pane and tab `pane_key` names. False when
    /// that pane is gone (or the workspace could not be entered).
    pub fn focus_agent_pane(&mut self, workspace: &str, pane_key: &str) -> bool {
        self.close_page();
        if !workspace.is_empty() {
            let target = PathBuf::from(workspace);
            let same = |a: &Path, b: &Path| {
                a == b || lumen_common::paths::canonicalize(a).is_ok_and(|a| a == b)
            };
            if !same(&target, &self.ws.cwd) {
                if !target.is_dir() {
                    return false;
                }
                self.open_workspace_row(workspace);
                if !same(&target, &self.ws.cwd) {
                    // An unsaved-changes prompt or another window holds the workspace.
                    return false;
                }
            }
        }
        self.sync_terminal_pane();
        let Some((group, tab)) = self.find_agent_pane(pane_key) else {
            return false;
        };
        if self.terms.floating.open && group != FLOATING_GROUP {
            self.toggle_floating_terminal();
        }
        if group == FLOATING_GROUP {
            if !self.terms.floating.open {
                self.open_floating_terminal();
            }
        } else if group == PRIMARY_GROUP {
            self.set_focused_group(group);
            self.open_terminal();
        } else {
            self.set_focused_group(group);
            self.select_group_tab(group, &TabKind::Terminal);
        }
        self.sync_terminal_pane();
        if let Some(index) = tab {
            self.terminal_select_tab(index);
        }
        self.focus_terminal();
        true
    }

    /// The group holding `pane_key`, with the strip index when it is not the active tab.
    fn find_agent_pane(&self, pane_key: &str) -> Option<(u32, Option<usize>)> {
        std::iter::once(&self.terms.term)
            .chain(self.terms.term_panes.values())
            .find_map(|pane| {
                let shell_key = format!("pane:{}", pane.group);
                let matches = |agent: Option<&crate::agent_hibernate::TabAgent>| match agent {
                    Some(agent) => agent.pane_key == pane_key,
                    None => shell_key == pane_key,
                };
                if matches(pane.agent.as_ref()) {
                    return Some((pane.group, None));
                }
                let position = pane
                    .tabs
                    .iter()
                    .position(|tab| matches(tab.agent.as_ref()))?;
                let index = if position < pane.tab_index {
                    position
                } else {
                    position + 1
                };
                Some((pane.group, Some(index)))
            })
    }

    /// Show or fold the rows a card hides behind "+N more".
    pub fn dashboard_toggle_agents(&mut self, path: &str) {
        let expanded = &mut self.pages.dashboard.expanded;
        if !expanded.remove(path) {
            expanded.insert(path.to_owned());
        }
    }

    /// Jump to what a notification target names. False when it no longer exists.
    pub(crate) fn open_notice_target(&mut self, target: &str) -> bool {
        if crate::pr_notice::is_pr_target(target) {
            return self.open_pr_notice(target);
        }
        if let Some((workspace, pane_key)) = parse_pane_target(target) {
            if let Some(run) = pane_key.strip_prefix(crate::orchestration::ORCHESTRATION_PANE) {
                self.open_orchestration_run(run);
                return true;
            }
            return self.focus_agent_pane(workspace, pane_key);
        }
        match self
            .chats
            .sessions
            .iter()
            .position(|session| session.id == target)
        {
            Some(index) => {
                self.select_session(index);
                true
            }
            None => false,
        }
    }

    /// Say on the status line that a notification target is gone.
    pub(crate) fn report_missing_target(&mut self) {
        self.status =
            StatusMessage::info(lumen_i18n::tr("state.msg.that_session_no_longer_exists"));
    }
}
