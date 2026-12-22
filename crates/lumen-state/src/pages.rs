//! Full-page overlays opened from slash commands and the palette: Stats, Session history,
//! Artifacts, Skills, Automations and the agent Dashboard board. One page is open at a time over the main card; each keeps its own scroll
//! offset and UI state in the modules that own it.

use std::cell::Cell;

use lumen_input::KeyInput;

use crate::State;
use crate::accounts::AccountsState;
use crate::artifacts::ArtifactsState;
use crate::automations_ui::AutomationsUi;
use crate::cli_accounts::CliAccountsState;
use crate::dashboard::DashboardState;
use crate::history::HistoryState;
use crate::skills::SkillsState;
use crate::stats::StatsState;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageKind {
    Stats,
    History,
    Artifacts,
    Skills,
    Automations,
    Dashboard,
    Orchestration,
    Mobile,
    /// A panel or page a plugin draws, or a plugin's detail; not in [`PageKind::ALL`].
    Plugin,
}

impl PageKind {
    pub const ALL: [Self; 8] = [
        Self::Stats,
        Self::History,
        Self::Artifacts,
        Self::Skills,
        Self::Automations,
        Self::Dashboard,
        Self::Orchestration,
        Self::Mobile,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Stats => "Usage & cost",
            Self::History => "Session history",
            Self::Artifacts => "Artifacts",
            Self::Skills => "Skills",
            Self::Automations => "Automations",
            Self::Dashboard => "Dashboard",
            Self::Orchestration => "Orchestration",
            Self::Mobile => "Mobile",
            Self::Plugin => "Plugin",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Stats => "Tokens and cost by day, model and session",
            Self::History => {
                "Every session across workspaces: search, filter, fork, export, delete"
            }
            Self::Artifacts => "Files the agent created or changed in each session",
            Self::Skills => "Skills and commands from .claude, .agents and .lumen",
            Self::Automations => "Scheduled prompts, run history and fresh worktrees",
            Self::Dashboard => "Agents grouped by what they need from you",
            Self::Orchestration => "Task graphs, agent dispatches, gates and messages",
            Self::Mobile => "Pair your phone and control Lumen remotely",
            Self::Plugin => "Drawn by a plugin",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Stats => "stats",
            Self::History => "history",
            Self::Artifacts => "artifacts",
            Self::Skills => "skills",
            Self::Automations => "automations",
            Self::Dashboard => "dashboard",
            Self::Orchestration => "orchestration",
            Self::Mobile => "mobile",
            Self::Plugin => "plugin",
        }
    }

    const fn slot(self) -> usize {
        match self {
            Self::Stats => 0,
            Self::History => 1,
            Self::Artifacts => 2,
            Self::Skills => 3,
            Self::Automations => 4,
            Self::Dashboard => 5,
            Self::Orchestration => 6,
            Self::Mobile => 7,
            Self::Plugin => 8,
        }
    }
}

/// Page host state and every page's own state. One `State` field keeps the root struct compact.
#[derive(Debug, Default)]
pub(crate) struct Pages {
    pub(crate) open: Option<PageKind>,
    scroll: [f32; 9],
    /// Content and visible height last reported by the view for the open page.
    extent: Cell<(f32, f32)>,
    pub(crate) stats: StatsState,
    pub(crate) history: HistoryState,
    pub(crate) artifacts: ArtifactsState,
    pub(crate) skills: SkillsState,
    pub(crate) accounts: AccountsState,
    pub(crate) cli_accounts: CliAccountsState,
    pub(crate) automations: AutomationsUi,
    pub(crate) dashboard: DashboardState,
}

impl Pages {
    pub(crate) fn open(&mut self, kind: PageKind) {
        self.open = Some(kind);
        self.scroll[kind.slot()] = 0.0;
        self.extent.set((0.0, 0.0));
    }

    fn scroll_offset(&self, kind: PageKind) -> f32 {
        self.scroll[kind.slot()]
    }
}

impl State {
    /// The page currently covering the main card, if any.
    pub fn page(&self) -> Option<PageKind> {
        self.pages.open
    }

    /// Show `kind`. Pages and Settings are peers, so opening one closes the other.
    pub(crate) fn route_to_page(&mut self, kind: PageKind) {
        if self.center_tab() == crate::CenterTab::Settings {
            self.close_settings();
        }
        self.pages.open(kind);
    }

    pub(crate) fn close_page(&mut self) {
        self.pages.open = None;
        self.pages.extent.set((0.0, 0.0));
        self.save();
    }

    /// Close whichever page is open (the page header's close button and Escape).
    pub fn close_open_page(&mut self) {
        if self.pages.open.is_some() {
            self.close_page();
        }
    }

    pub fn page_scroll(&self) -> f32 {
        self.pages
            .open
            .map_or(0.0, |kind| self.pages.scroll_offset(kind))
    }

    pub fn open_page_max_scroll(&self) -> f32 {
        let (content, view) = self.pages.extent.get();
        (content - view).max(0.0)
    }

    /// The view reports the open page's content and visible height.
    pub fn report_page_extent(&self, content_h: f32, view_h: f32) {
        if content_h.is_finite() && view_h.is_finite() && content_h >= 0.0 && view_h > 0.0 {
            self.pages.extent.set((content_h, view_h));
        }
    }

    pub(crate) fn scroll_page(&mut self, delta: f32) {
        let Some(kind) = self.pages.open else {
            return;
        };
        if !delta.is_finite() {
            return;
        }
        let max = self.open_page_max_scroll();
        let slot = &mut self.pages.scroll[kind.slot()];
        *slot = (*slot - delta).clamp(0.0, max);
    }

    /// Open the app-level Mobile page.
    pub fn open_mobile_page(&mut self) {
        self.route_to_page(PageKind::Mobile);
    }

    /// Open one of the full pages by command name (`stats`, `history`, `artifacts`, `skills`).
    pub fn open_page(&mut self, kind: PageKind) {
        match kind {
            PageKind::Stats => self.open_stats_page(),
            PageKind::History => self.open_history_page(),
            PageKind::Artifacts => self.open_artifacts_page(),
            PageKind::Skills => self.open_skills_page(),
            PageKind::Automations => self.open_automations_page(),
            PageKind::Dashboard => self.open_dashboard_page(),
            PageKind::Orchestration => self.open_orchestration_page(),
            PageKind::Mobile => self.open_mobile_page(),
            // Opened with a surface (`open_plugin_surface`); without one there is nothing to show.
            PageKind::Plugin => {}
        }
    }

    /// Keys while a page is open: Escape closes it; History and Skills take typed search text.
    /// True when the key was consumed.
    pub(crate) fn page_key(&mut self, key: &KeyInput) -> bool {
        // A plugin form field takes keys wherever its panel or page is drawn.
        if self.plugin_page_key(key) {
            return true;
        }
        let Some(kind) = self.pages.open else {
            return false;
        };
        if kind == PageKind::Automations && self.automation_page_key(key) {
            return true;
        }
        if kind == PageKind::Skills && self.skills_page_key(key) {
            return true;
        }
        if kind == PageKind::Artifacts
            && matches!(
                key,
                KeyInput::Text(_)
                    | KeyInput::Backspace
                    | KeyInput::Delete
                    | KeyInput::Left
                    | KeyInput::Right
                    | KeyInput::Home
                    | KeyInput::End
            )
        {
            crate::composer_field::field::edit_field_key(&mut self.pages.artifacts.query, key);
            self.artifacts_filter_changed();
            return true;
        }
        match key {
            KeyInput::Escape => {
                self.close_page();
                true
            }
            KeyInput::Text(text)
                if matches!(
                    kind,
                    PageKind::History | PageKind::Skills | PageKind::Dashboard
                ) =>
            {
                let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
                if clean.is_empty() {
                    return true;
                }
                if kind == PageKind::Dashboard {
                    let mut query = self.dashboard_query().to_owned();
                    query.push_str(&clean);
                    self.dashboard_set_query(&query);
                } else if kind == PageKind::History {
                    let mut query = self.history_query().to_owned();
                    query.push_str(&clean);
                    self.history_set_query(&query);
                } else {
                    let mut query = self.pages.skills.query.clone();
                    query.push_str(&clean);
                    self.skills_set_query(&query);
                }
                true
            }
            KeyInput::Backspace
                if matches!(
                    kind,
                    PageKind::History | PageKind::Skills | PageKind::Dashboard
                ) =>
            {
                if kind == PageKind::Dashboard {
                    let mut query = self.dashboard_query().to_owned();
                    query.pop();
                    self.dashboard_set_query(&query);
                } else if kind == PageKind::History {
                    let mut query = self.history_query().to_owned();
                    query.pop();
                    self.history_set_query(&query);
                } else {
                    let mut query = self.pages.skills.query.clone();
                    query.pop();
                    self.skills_set_query(&query);
                }
                true
            }
            KeyInput::Down if kind == PageKind::Artifacts => {
                let count = self.artifacts().len();
                if count > 0 {
                    let next = (self.artifacts_selected() + 1).min(count.saturating_sub(1));
                    self.artifacts_select(next);
                }
                true
            }
            KeyInput::Up if kind == PageKind::Artifacts => {
                let current = self.artifacts_selected();
                self.artifacts_select(current.saturating_sub(1));
                true
            }
            KeyInput::Down | KeyInput::Up if kind == PageKind::Skills => {
                let count = self.skills_visible().len();
                if count > 0 {
                    let step = if matches!(key, KeyInput::Down) { 1 } else { -1 };
                    let current = self.pages.skills.selected as isize + step;
                    let next = current.clamp(0, count as isize - 1) as usize;
                    self.pages.skills.selected = next;
                }
                true
            }
            _ => false,
        }
    }
}
