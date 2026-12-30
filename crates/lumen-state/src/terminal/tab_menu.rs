//! Terminal and tab menu rows beyond the shared ones: this pane's own zoom, the copy-id rows,
//! forking the agent session a terminal tab runs, and tab colours and names.

use lumen_agents::sleep::SessionRef;
use lumen_core::tabs::{TAB_COLOR_COUNT, TabKind};

use crate::State;
use crate::agent_hibernate::find_session;
use crate::status::StatusMessage;
use lumen_common::host::home_dir;

/// Smallest and largest font size a pane's own zoom reaches, in px.
const PANE_FONT_MIN: f32 = 8.0;
const PANE_FONT_MAX: f32 = 32.0;

/// Names of the tab colour palette, in index order. The view paints the same indexes.
pub(crate) const TAB_COLOR_NAMES: [&str; TAB_COLOR_COUNT as usize] = [
    "Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Pink", "Gray",
];

/// Whether the agent's CLI can resume a conversation into a copy of it.
fn can_fork(agent: &str) -> bool {
    lumen_agents::spec(agent).is_some_and(|spec| spec.fork.is_some())
}

impl State {
    // ---- per-pane zoom ----

    /// Font size in px of the active terminal pane: its own zoom, else the Settings size.
    pub fn terminal_font_px(&self) -> f32 {
        self.terms.term.font_zoom.map_or_else(
            || self.app.settings_ui.prefs().terminal_font_size(),
            |zoom| zoom.clamp(PANE_FONT_MIN, PANE_FONT_MAX),
        )
    }

    /// Row height in px of the active terminal pane (its font times the line height).
    pub fn terminal_row_px(&self) -> f32 {
        let prefs = self.app.settings_ui.prefs();
        let row = self.terminal_font_px() * prefs.terminal_line_height();
        (row * 100.0).round() / 100.0
    }

    /// Whether the active pane has its own zoom.
    pub fn terminal_pane_zoomed(&self) -> bool {
        self.terms.term.font_zoom.is_some()
    }

    /// Zoom only the active terminal pane: `dir` is `1` in, `-1` out, `0` back to the Settings
    /// size. Other panes and the saved preference stay as they are.
    pub(crate) fn zoom_terminal_pane(&mut self, dir: i32) {
        let global = self.app.settings_ui.prefs().terminal_font_size();
        if dir == 0 {
            self.terms.term.font_zoom = None;
        } else {
            let next = (self.terminal_font_px() + dir as f32).clamp(PANE_FONT_MIN, PANE_FONT_MAX);
            self.terms.term.font_zoom = Some((next * 2.0).round() / 2.0);
        }
        let percent = (self.terminal_font_px() / global * 100.0).round();
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "automation_dash.terminal.zoom",
            &[(
                "percent",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&percent)),
            )],
        ));
    }

    // ---- ids ----

    /// Id of the active terminal pane (`pane-<group>`; `pane-0` is the centre pane).
    pub fn terminal_pane_id(&self) -> String {
        format!("pane-{}", self.terms.term.group)
    }

    /// Id of the active terminal tab: its pane and its place among the pane's terminal tabs.
    pub fn terminal_tab_id(&self) -> String {
        format!(
            "{}.t{}",
            self.terminal_pane_id(),
            self.terms.term.tab_index + 1
        )
    }

    /// Copy the active pane's id.
    pub(crate) fn terminal_copy_pane_id(&mut self) {
        self.sync_terminal_pane();
        let id = self.terminal_pane_id();
        self.copy_text(&id, "pane id");
    }

    /// Copy the active terminal tab's id.
    pub(crate) fn terminal_copy_terminal_id(&mut self) {
        self.sync_terminal_pane();
        let id = self.terminal_tab_id();
        self.copy_text(&id, "terminal id");
    }

    // ---- agent session ----

    /// Whether the active terminal tab runs a catalog agent.
    pub fn terminal_has_agent(&self) -> bool {
        self.terms.term.agent.is_some()
    }

    /// Whether the agent of the active terminal tab can fork its session.
    pub fn terminal_agent_can_fork(&self) -> bool {
        self.terms
            .term
            .agent
            .as_ref()
            .is_some_and(|agent| can_fork(agent.agent))
    }

    /// The agent id and conversation of the active terminal tab, read from the agent's own
    /// session files when the tab has not learned it yet. Reports why when there is none.
    fn terminal_agent_session(&mut self) -> Option<(&'static str, SessionRef)> {
        let Some(agent) = self.terms.term.agent.as_ref() else {
            self.status = StatusMessage::info(lumen_i18n::tr("automation_dash.fork.no_agent"));
            return None;
        };
        let name = agent.agent;
        if let Some(session) = &agent.session {
            return Some((name, session.clone()));
        }
        let (cwd, launched) = (agent.cwd.clone(), agent.launched);
        let home = self.fleet.agent_launch.sessions_home().or_else(home_dir);
        let found = home.and_then(|home| find_session(&home, &cwd, name, launched));
        let Some(found) = found else {
            self.status = StatusMessage::info(lumen_i18n::tr("automation_dash.fork.no_session"));
            return None;
        };
        if let Some(agent) = self.terms.term.agent.as_mut() {
            agent.session = Some(found.clone());
        }
        Some((name, found))
    }

    /// Copy the conversation id of the agent in the active terminal tab.
    pub(crate) fn terminal_copy_agent_session_id(&mut self) {
        self.sync_terminal_pane();
        if let Some((_, session)) = self.terminal_agent_session() {
            self.copy_text(&session.id, "session id");
        }
    }

    /// Start a copy of the active tab's agent conversation in a new terminal tab.
    pub(crate) fn terminal_fork_agent_session(&mut self) {
        self.sync_terminal_pane();
        let Some((agent, session)) = self.terminal_agent_session() else {
            return;
        };
        if !can_fork(agent) {
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "automation_dash.fork.unsupported",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&agent)),
                )],
            ));
            return;
        }
        self.fork_agent_session(agent, &session.id);
    }

    /// Clear the name given to the active terminal tab.
    pub(crate) fn terminal_clear_title(&mut self) {
        self.sync_terminal_pane();
        self.terminal_set_title("");
    }

    // ---- tab colour, name and id ----

    /// Colour index of a tab, in whichever strip holds it.
    pub fn tab_color(&self, kind: &TabKind) -> Option<u8> {
        self.layout.bench.tab_color(kind)
    }

    /// The name the user gave a tab, in whichever strip holds it.
    pub fn tab_title_override(&self, kind: &TabKind) -> Option<&str> {
        self.layout.bench.tab_title(kind)
    }

    /// Give a tab an accent colour (`None` clears it).
    pub(crate) fn set_tab_color(&mut self, group: u32, kind: &TabKind, color: Option<u8>) {
        if self.layout.bench.set_tab_color(group, kind, color) {
            self.save();
        }
    }

    /// Name a tab (empty restores its own title).
    pub(crate) fn set_tab_title(&mut self, group: u32, kind: &TabKind, title: &str) {
        if self.layout.bench.set_tab_title(group, kind, title) {
            self.save();
        }
    }

    /// Copy the id of a tab.
    pub(crate) fn copy_tab_id(&mut self, kind: &TabKind) {
        let id = crate::tabs::tab_id_from_kind(kind);
        self.copy_text(&id, "tab id");
    }
}
