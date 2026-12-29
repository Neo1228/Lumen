//! The destination model. The window shows exactly one destination: the chat workbench, or one
//! page covering it (Inbox, Tasks, Automations, Artifacts, Skills, History, Stats, Dashboard,
//! Settings, ...). A single `Option<PageKind>` holds it, so two destinations can never stack.
//! Each page keeps its own scroll offset and UI state in the modules that own it.

use std::cell::{Cell, RefCell};

use lumen_core::tabs::TabKind;
use lumen_input::KeyInput;

use crate::State;
use crate::accounts::AccountsState;
use crate::artifacts::ArtifactsState;
use crate::automations_ui::AutomationsUi;
use crate::cli_accounts::CliAccountsState;
use crate::dashboard::DashboardState;
use crate::history::HistoryState;
use crate::session_nav::Place;
use crate::skills::SkillsState;
use crate::stats::StatsState;
use crate::types::FocusArea;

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
    Inbox,
    Tasks,
    Settings,
    /// What the chat on screen ran, changed and spent.
    Evidence,
}

impl PageKind {
    pub const ALL: [Self; 12] = [
        Self::Stats,
        Self::History,
        Self::Artifacts,
        Self::Skills,
        Self::Automations,
        Self::Dashboard,
        Self::Orchestration,
        Self::Mobile,
        Self::Evidence,
        Self::Inbox,
        Self::Tasks,
        Self::Settings,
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
            Self::Inbox => "Inbox",
            Self::Tasks => "Tasks",
            Self::Settings => "Settings",
            Self::Evidence => "Evidence",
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
            Self::Inbox => "Turns, approvals and jobs that finished while you were elsewhere",
            Self::Tasks => "Issues and pull requests from your task sources",
            Self::Settings => "Preferences for Lumen",
            Self::Evidence => {
                "What each turn ran, changed and spent, next to what the reply claimed"
            }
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
            Self::Inbox => "inbox",
            Self::Tasks => "tasks",
            Self::Settings => "settings",
            Self::Evidence => "evidence",
        }
    }

    /// Inbox, Tasks and Settings lay themselves out and keep their own scroll and keys; every
    /// other page scrolls and takes keys through the page host.
    pub const fn hosts_itself(self) -> bool {
        matches!(self, Self::Inbox | Self::Tasks | Self::Settings)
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
            Self::Inbox => 9,
            Self::Tasks => 10,
            Self::Settings => 11,
            Self::Evidence => 12,
        }
    }
}

/// Page host state and every page's own state. One `State` field keeps the root struct compact.
#[derive(Debug, Default)]
pub(crate) struct Pages {
    pub(crate) open: Option<PageKind>,
    scroll: [Cell<f32>; 13],
    /// Element a keyboard move asked the page to scroll into view, until the view has.
    reveal: RefCell<Option<String>>,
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
        self.scroll[kind.slot()].set(0.0);
        self.reveal.borrow_mut().take();
        self.extent.set((0.0, 0.0));
    }

    fn scroll_offset(&self, kind: PageKind) -> f32 {
        self.scroll[kind.slot()].get()
    }
}

impl State {
    /// The route: the page covering the workbench, or `None` for the chat.
    pub fn page(&self) -> Option<PageKind> {
        self.pages.open
    }

    /// Whether the open page scrolls and takes keys through the page host.
    pub(crate) fn page_hosted(&self) -> bool {
        self.pages.open.is_some_and(|kind| !kind.hosts_itself())
    }

    /// Make `kind` the route, replacing whatever page was open.
    pub(crate) fn route_to_page(&mut self, kind: PageKind) {
        if self.pages.open == Some(kind) {
            self.pages.open(kind);
            return;
        }
        let from = self.place();
        self.drop_page();
        if self.preview.browser_ui.open {
            self.browser_hide_panel();
        }
        self.pages.open(kind);
        self.set_focus(FocusArea::Chat);
        self.note_navigation(from);
    }

    /// State written by earlier builds carried destinations as tabs; they are routes now, so a
    /// restored layout drops them.
    pub(crate) fn drop_destination_tabs(&mut self) {
        let mut emptied = false;
        for legacy in [TabKind::Settings, TabKind::Inbox, TabKind::Tasks] {
            emptied |= self.layout.bench.close(&legacy).primary_emptied;
        }
        if emptied && let Some(id) = self.active_session().map(|session| session.id.clone()) {
            self.layout.bench.show_in_primary(TabKind::Session(id));
        }
    }

    /// Back to the workbench.
    pub(crate) fn close_page(&mut self) {
        let Some(kind) = self.pages.open else {
            return;
        };
        self.drop_page();
        if kind == PageKind::Settings
            && let Some(key) = self.app.settings_ui.rail_focus.take()
        {
            self.request_focus_key(&key);
        }
        match self.layout.bench.center() {
            TabKind::Browser => self.browser_show_panel(),
            TabKind::Terminal => self.set_focus(FocusArea::Terminal),
            _ => {}
        }
        self.sync_browser_pane();
        self.normalize_terminal_focus();
        self.note_page_closed(kind);
        self.save();
    }

    /// Close the route without showing anything else; the caller shows a workbench tab next.
    pub(crate) fn drop_page(&mut self) {
        let dropped = self.pages.open.take();
        if dropped == Some(PageKind::Settings) {
            self.settings_leave();
        }
        self.pages.extent.set((0.0, 0.0));
        // A browser in a split pane was parked behind the page.
        if dropped.is_some() {
            self.sync_browser_pane();
        }
    }

    /// Settings, Inbox and Tasks are routes, never tabs: a request for one as a tab shows the
    /// route. True when `tab` was one of them.
    pub(crate) fn open_destination(&mut self, tab: &TabKind) -> bool {
        match tab {
            TabKind::Settings => self.show_settings(),
            TabKind::Inbox => self.open_inbox(),
            TabKind::Tasks => self.open_tasks(),
            _ => return false,
        }
        true
    }

    /// Show a workbench tab in the primary pane, leaving any page that covers it.
    pub(crate) fn show_tab(&mut self, tab: TabKind) {
        let from = self.pages.open.map(Place::Page);
        self.drop_page();
        self.layout.bench.show_in_primary(tab);
        if let Some(from) = from {
            self.note_navigation(from);
        }
    }

    /// Close whichever page is open (the page header's close button and Escape).
    pub fn close_open_page(&mut self) {
        self.close_page();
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
        let slot = &self.pages.scroll[kind.slot()];
        slot.set((slot.get() - delta).clamp(0.0, max));
    }

    /// Move keyboard focus to the element `key` of the open page and scroll it into view.
    pub(crate) fn focus_page_row(&mut self, key: &str) {
        self.request_focus_key(key);
        *self.pages.reveal.borrow_mut() = Some(key.to_owned());
    }

    /// The element the view should scroll into view, once.
    pub fn take_page_reveal(&self) -> Option<String> {
        self.pages.reveal.borrow_mut().take()
    }

    /// The view scrolled the open page to `offset` to reveal a focused row.
    pub fn report_page_scroll(&self, offset: f32) {
        if let Some(kind) = self.pages.open
            && offset.is_finite()
        {
            self.pages.scroll[kind.slot()].set(offset.max(0.0));
        }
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
            PageKind::Inbox => self.open_inbox(),
            PageKind::Tasks => self.open_tasks(),
            PageKind::Settings => self.show_settings(),
            PageKind::Evidence => self.open_evidence_page(),
            // Opened with a surface (`open_plugin_surface`); without one there is nothing to show.
            PageKind::Plugin => {
                if self.plugin_surface_view().is_some() {
                    self.route_to_page(PageKind::Plugin);
                }
            }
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
        // The device screen takes typing while it is on show.
        if kind == PageKind::Mobile && self.emulator_screen_key(key) {
            return true;
        }
        // These keep their own key handling, keyed on the centre tab they report.
        if kind.hosts_itself() {
            return false;
        }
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
            KeyInput::Down | KeyInput::Up if kind == PageKind::History => {
                self.history_focus_step(matches!(key, KeyInput::Down));
                true
            }
            KeyInput::Down | KeyInput::Up if kind == PageKind::Skills => {
                let count = self.skills_visible().len();
                if count > 0 {
                    let step = if matches!(key, KeyInput::Down) { 1 } else { -1 };
                    let current = self.pages.skills.selected as isize + step;
                    let next = current.clamp(0, count as isize - 1) as usize;
                    self.pages.skills.selected = next;
                    // Focus follows, so Enter opens the entry and Shift+F10 its menu.
                    self.focus_page_row(&format!("skills.item.{next}"));
                }
                true
            }
            _ => false,
        }
    }
}
