//! Session history: a searchable, filterable list of every session with workspace and model
//! attribution from the usage ledger, plus open, fork, delete, export and bulk actions.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use lumen_core::timeutil::now_secs;

use crate::State;
use crate::model::{RoleKind, Session};
use crate::session::{ColdHits, Needle};
use crate::types::FocusArea;

mod actions;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryRange {
    #[default]
    Any,
    Day,
    Week,
    Month,
}

impl HistoryRange {
    pub const ALL: [Self; 4] = [Self::Any, Self::Day, Self::Week, Self::Month];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Any => "Any time",
            Self::Day => "Last 24 hours",
            Self::Week => "Last 7 days",
            Self::Month => "Last 30 days",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Any => "All",
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Any => Self::Day,
            Self::Day => Self::Week,
            Self::Week => Self::Month,
            Self::Month => Self::Any,
        }
    }

    fn since(self, now: u64) -> Option<u64> {
        let secs = match self {
            Self::Any => return None,
            Self::Day => 86_400,
            Self::Week => 7 * 86_400,
            Self::Month => 30 * 86_400,
        };
        Some(now.saturating_sub(secs))
    }
}

/// Workspace and model learned from the usage ledger for one session.
#[derive(Clone, Debug, Default)]
pub(crate) struct SessionMeta {
    workspace: String,
    model: String,
}

#[derive(Debug, Default)]
pub(crate) struct HistoryState {
    pub(crate) query: String,
    /// List agent CLI sessions instead of Lumen chats.
    pub(crate) cli: bool,
    pub(crate) workspace: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) errors_only: bool,
    pub(crate) range: HistoryRange,
    pub(crate) selected: HashSet<String>,
    pub(crate) last_action: String,
    meta: HashMap<String, SessionMeta>,
    meta_loaded: bool,
    confirm_delete: Option<Instant>,
    /// The rows of the last build; dropped when the attribution reloads.
    cache: RefCell<Option<(RowsKey, Arc<[HistoryRow]>)>>,
    #[cfg(any(test, feature = "test-support"))]
    forced_pending: bool,
}

/// Everything the rows are made from, apart from the selection.
#[derive(Debug, PartialEq)]
struct RowsKey {
    query: String,
    workspace: Option<String>,
    model: Option<String>,
    errors_only: bool,
    range: HistoryRange,
    /// The minute a date filter was applied, as its cut-off moves with the clock.
    minute: u64,
    /// Follows a locale change: rows hold translated words.
    unknown: String,
    content: u64,
    cold_answered: bool,
}

/// One row of the Session history page.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRow {
    pub index: usize,
    pub session_id: String,
    pub title: String,
    pub updated: u64,
    pub workspace: String,
    pub model: String,
    pub tokens: u64,
    pub cost: f64,
    pub messages: usize,
    pub errors: usize,
    pub preview: String,
    pub selected: bool,
}

impl HistoryRow {
    pub fn has_errors(&self) -> bool {
        self.errors > 0
    }
}

impl State {
    /// Reload workspace/model attribution from the usage ledger.
    pub(crate) fn history_refresh(&mut self) {
        self.stats_reload();
        let mut meta: HashMap<String, SessionMeta> = HashMap::new();
        for entry in &self.pages.stats.entries {
            if entry.session_id.is_empty() {
                continue;
            }
            let slot = meta.entry(entry.session_id.clone()).or_default();
            if !entry.workspace.is_empty() {
                slot.workspace.clone_from(&entry.workspace);
            }
            if !entry.model.is_empty() {
                slot.model = entry.model_label();
            }
        }
        let active_id = self.active_session().map(|session| session.id.clone());
        let active_meta = SessionMeta {
            workspace: self.ws.cwd.display().to_string(),
            model: self.models.model.clone(),
        };
        if let Some(id) = active_id {
            meta.entry(id).or_insert(active_meta);
        }
        self.pages.history.meta = meta;
        self.pages.history.meta_loaded = true;
        self.pages.history.cache.take();
        let known: HashSet<String> = self
            .chats
            .sessions
            .iter()
            .map(|session| session.id.clone())
            .collect();
        self.pages.history.selected.retain(|id| known.contains(id));
    }

    fn history_ensure_loaded(&mut self) {
        if !self.pages.history.meta_loaded {
            self.history_refresh();
        }
    }

    fn history_workspace_of(&self, session: &Session) -> String {
        self.pages
            .history
            .meta
            .get(&session.id)
            .map(|meta| meta.workspace.clone())
            .filter(|workspace| !workspace.is_empty())
            .unwrap_or_else(|| lumen_i18n::tr("korean.msg.unknown_workspace"))
    }

    /// Workspace recorded for `session_id` by the usage ledger, when known.
    pub(crate) fn history_session_workspace(&self, session_id: &str) -> Option<String> {
        self.pages
            .history
            .meta
            .get(session_id)
            .map(|meta| meta.workspace.clone())
            .filter(|workspace| !workspace.is_empty())
    }

    fn history_model_of(&self, session: &Session) -> String {
        self.pages
            .history
            .meta
            .get(&session.id)
            .map(|meta| meta.model.clone())
            .filter(|model| !model.is_empty())
            .unwrap_or_else(|| "unknown".to_owned())
    }

    /// Distinct workspaces seen in the current session list (for the filter menu).
    pub fn history_workspaces(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .chats
            .sessions
            .iter()
            .map(|session| self.history_workspace_of(session))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Distinct models seen in the current session list (for the filter menu).
    pub fn history_models(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .chats
            .sessions
            .iter()
            .map(|session| self.history_model_of(session))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    pub fn history_query(&self) -> &str {
        if self.pages.history.cli {
            return &self.fleet.agent_history.query;
        }
        &self.pages.history.query
    }

    pub fn history_workspace_filter(&self) -> Option<&str> {
        self.pages.history.workspace.as_deref()
    }

    pub fn history_model_filter(&self) -> Option<&str> {
        self.pages.history.model.as_deref()
    }

    /// Whether the rows last built still lack the cold transcripts a worker is reading.
    pub fn history_search_pending(&self) -> bool {
        let page = &self.pages.history;
        #[cfg(any(test, feature = "test-support"))]
        if page.forced_pending {
            return true;
        }
        page.cache
            .borrow()
            .as_ref()
            .is_some_and(|(key, _)| !key.query.is_empty() && !key.cold_answered)
    }

    /// Show the page as it looks while cold transcripts are read, which no test can time.
    #[cfg(any(test, feature = "test-support"))]
    pub fn hold_history_search_pending(&mut self) {
        self.pages.history.forced_pending = true;
    }

    pub fn history_errors_only(&self) -> bool {
        self.pages.history.errors_only
    }

    pub fn history_range(&self) -> HistoryRange {
        self.pages.history.range
    }

    pub fn history_selected_count(&self) -> usize {
        self.history_selected_shown().count()
    }

    pub fn history_last_action(&self) -> &str {
        &self.pages.history.last_action
    }

    /// Whether `session` passes the query and every filter of the page.
    fn history_matches(&self, session: &Session, needle: &Needle, cold: &ColdHits) -> bool {
        let page = &self.pages.history;
        if page
            .range
            .since(now_secs())
            .is_some_and(|since| session.updated < since)
        {
            return false;
        }
        if page
            .workspace
            .as_deref()
            .is_some_and(|want| want != self.history_workspace_of(session))
        {
            return false;
        }
        if page
            .model
            .as_deref()
            .is_some_and(|want| want != self.history_model_of(session))
        {
            return false;
        }
        if page.errors_only && self.transcript_totals(session).2 == 0 {
            return false;
        }
        needle.is_empty()
            || needle.matches(&session.title)
            || self.transcript_contains(session, needle, cold)
    }

    /// Selected sessions the filters show: the ones bulk actions work on.
    fn history_selected_shown(&self) -> impl Iterator<Item = (usize, &Session)> {
        let selected = &self.pages.history.selected;
        let rows = if selected.is_empty() {
            Arc::default()
        } else {
            self.history_shared_rows()
        };
        (0..rows.len()).filter_map(move |at| {
            let row = rows
                .get(at)
                .filter(|row| selected.contains(&row.session_id))?;
            Some((row.index, self.chats.sessions.get(row.index)?))
        })
    }

    /// A cheap digest of what the rows read from the sessions: no message text is visited.
    fn history_content(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        for session in &self.chats.sessions {
            session.id.hash(&mut hasher);
            session.title.hash(&mut hasher);
            session.updated.hash(&mut hasher);
            self.cold_message_count(&session.id).hash(&mut hasher);
            session.messages.len().hash(&mut hasher);
            for msg in &session.messages {
                (msg.text.len(), msg.tokens, msg.error).hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// Filter the session list. Rows keep the session order (newest first).
    pub fn history_rows(&self) -> Vec<HistoryRow> {
        let mut rows = self.history_shared_rows().to_vec();
        for row in &mut rows {
            row.selected = self.pages.history.selected.contains(&row.session_id);
        }
        rows
    }

    /// The rows, rebuilt only when something they show changed. `selected` is not kept current.
    fn history_shared_rows(&self) -> Arc<[HistoryRow]> {
        let page = &self.pages.history;
        let needle = Needle::new(&page.query);
        let cold = if needle.is_empty() {
            None
        } else {
            self.cold_hits(&needle)
        };
        let key = RowsKey {
            query: needle.as_str().to_owned(),
            workspace: page.workspace.clone(),
            model: page.model.clone(),
            errors_only: page.errors_only,
            range: page.range,
            minute: page.range.since(now_secs()).map_or(0, |since| since / 60),
            unknown: lumen_i18n::tr("korean.msg.unknown_workspace"),
            content: self.history_content(),
            cold_answered: cold.is_some(),
        };
        if let Some((cached, rows)) = page.cache.borrow().as_ref()
            && *cached == key
        {
            return Arc::clone(rows);
        }
        let rows: Arc<[HistoryRow]> = self.history_build_rows(&needle, &cold).into();
        *page.cache.borrow_mut() = Some((key, Arc::clone(&rows)));
        rows
    }

    fn history_build_rows(&self, needle: &Needle, cold: &ColdHits) -> Vec<HistoryRow> {
        self.chats
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| self.history_matches(session, needle, cold))
            .map(|(index, session)| {
                let (tokens, cost, errors) = self.transcript_totals(session);
                let preview = self
                    .transcript_last_line(session)
                    .map(|(role, line)| {
                        let role = match role {
                            RoleKind::User => lumen_i18n::tr("settings_a.bots_ui.you"),
                            RoleKind::Assistant => lumen_i18n::tr("settings.agent"),
                            RoleKind::System => lumen_i18n::tr("settings.system"),
                        };
                        format!("{role}: {line}")
                    })
                    .unwrap_or_default();
                HistoryRow {
                    index,
                    session_id: session.id.clone(),
                    title: session.title.clone(),
                    updated: session.updated,
                    workspace: self.history_workspace_of(session),
                    model: self.history_model_of(session),
                    tokens,
                    cost,
                    messages: self.transcript_len(session),
                    errors,
                    preview,
                    selected: false,
                }
            })
            .collect()
    }

    pub fn history_set_query(&mut self, query: &str) {
        if self.pages.history.cli {
            self.set_agent_history_query(query.to_owned());
            return;
        }
        self.pages.history.query = query.to_owned();
    }

    pub fn history_clear_query(&mut self) {
        if self.pages.history.cli {
            self.set_agent_history_query(String::new());
            return;
        }
        self.pages.history.query.clear();
        self.chats.search_index.borrow_mut().release();
    }

    pub(crate) fn history_set_workspace(&mut self, workspace: Option<String>) {
        self.pages.history.workspace = workspace;
    }

    pub(crate) fn history_set_model(&mut self, model: Option<String>) {
        self.pages.history.model = model;
    }

    pub(crate) fn history_set_range(&mut self, range: HistoryRange) {
        self.pages.history.range = range;
    }

    pub fn history_toggle_errors(&mut self) {
        self.pages.history.errors_only = !self.pages.history.errors_only;
    }

    pub fn history_clear_filters(&mut self) {
        self.history_ensure_loaded();
        self.pages.history.query.clear();
        self.pages.history.workspace = None;
        self.pages.history.model = None;
        self.pages.history.errors_only = false;
        self.pages.history.range = HistoryRange::Any;
    }

    /// Down and Up on the history page move keyboard focus through the rows, so Enter opens
    /// one and Shift+F10 opens its menu. Down from the search field starts at the first row.
    pub(crate) fn history_focus_step(&mut self, down: bool) {
        let rows = self.history_rows();
        if rows.is_empty() {
            return;
        }
        let current = self.keyboard_focused_key().and_then(|key| {
            let id = ["history.open.", "history.more.", "history.select."]
                .iter()
                .find_map(|prefix| key.strip_prefix(prefix))?;
            rows.iter().position(|row| row.session_id == id)
        });
        let next = match current {
            None => 0,
            Some(at) if down => (at + 1).min(rows.len() - 1),
            Some(at) => at.saturating_sub(1),
        };
        if let Some(row) = rows.get(next) {
            let key = format!("history.open.{}", row.session_id);
            self.focus_page_row(&key);
        }
    }
}

impl State {
    /// `/history [query]`: open the Session history page, optionally pre-filtered.
    pub(crate) fn slash_history(&mut self, rest: &str) {
        self.open_history_page();
        let query = rest.trim();
        if !query.is_empty() {
            self.history_set_query(query);
        }
    }

    /// Open the session history page and refresh its filters.
    pub fn open_history_page(&mut self) {
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.history_refresh();
        self.route_to_page(crate::PageKind::History);
        self.set_focus(FocusArea::Chat);
        self.save();
    }
}

/// Scene: filtered session history with workspace, model and error badges.
impl State {
    pub(crate) fn scene_history(&mut self) {
        self.scene_usage_sessions();
        if let Some(session) = self.chats.sessions.first_mut() {
            session.title = "Stream reconnect fix".to_owned();
        }
        // History rows print their age against the wall clock. The usage fixtures carry fixed
        // stamps, which count up minute by minute once the clock passes them and so change the
        // scene (and the regression-gate hash) with the time of day. Keep the rows ahead of the
        // clock, in the fixture order, so each one reads "now" whenever the scene is drawn.
        let ahead = now_secs() + 86_400;
        for (index, session) in self.chats.sessions.iter_mut().enumerate() {
            session.updated = ahead - index as u64 * 60;
        }
        self.open_history_page();
    }
}
