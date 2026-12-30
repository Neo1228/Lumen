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
use crate::pane_kinds::PageKind;
use crate::session_nav::Place;
use crate::skills::SkillsState;
use crate::stats::StatsState;
use crate::types::FocusArea;

impl PageKind {
    #[must_use]
    pub const fn title(self) -> &'static str {
        self.spec().title
    }

    #[must_use]
    pub const fn subtitle(self) -> &'static str {
        self.spec().subtitle
    }

    #[must_use]
    pub const fn key(self) -> &'static str {
        self.spec().key
    }

    /// Inbox, Tasks and Settings lay themselves out and keep their own scroll and keys; every
    /// other page scrolls and takes keys through the page host.
    #[must_use]
    pub const fn hosts_itself(self) -> bool {
        self.spec().hosts_itself
    }

    const fn slot(self) -> usize {
        self as usize
    }
}

/// Page host state and every page's own state. One `State` field keeps the root struct compact.
#[derive(Debug, Default)]
pub(crate) struct Pages {
    pub(crate) open: Option<PageKind>,
    scroll: [Cell<f32>; PageKind::ALL.len() + 1],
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
        (kind.spec().open)(self);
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
        let keys = &kind.spec().keys;
        // These keep their own key handling, keyed on the centre tab they report.
        if kind.hosts_itself() {
            return false;
        }
        if keys.first.is_some_and(|first| first(self, key)) {
            return true;
        }
        match key {
            KeyInput::Escape => self.close_page(),
            KeyInput::Text(text) => {
                let Some((query, set)) = keys.search else {
                    return false;
                };
                let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
                if !clean.is_empty() {
                    let mut text = query(self);
                    text.push_str(&clean);
                    set(self, &text);
                }
            }
            KeyInput::Backspace => {
                let Some((query, set)) = keys.search else {
                    return false;
                };
                let mut text = query(self);
                text.pop();
                set(self, &text);
            }
            KeyInput::Down | KeyInput::Up => {
                let Some(step) = keys.step else {
                    return false;
                };
                step(self, matches!(key, KeyInput::Down));
            }
            _ => return false,
        }
        true
    }
}
