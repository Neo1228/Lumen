//! Session history: a searchable, filterable list of every session with workspace and model
//! attribution from the usage ledger, plus open, fork, delete, export and bulk actions.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen_core::session::fresh_session_id;
use lumen_core::timeutil::now_secs;

use crate::State;
use crate::model::{Msg, RoleKind, Session};
use crate::session::shareable_text;
use crate::status::StatusMessage;
use crate::types::FocusArea;

/// Data-directory subfolder for exported transcripts.
const EXPORTS_DIR: &str = "exports";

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
            .unwrap_or_else(|| crate::i18n::tr("korean.msg.unknown_workspace"))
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
    fn history_matches(&self, session: &Session) -> bool {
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
        let query = page.query.trim().to_lowercase();
        query.is_empty()
            || session.title.to_lowercase().contains(&query)
            || self.transcript_contains(session, &query)
    }

    /// Selected sessions the filters show: the ones bulk actions work on.
    fn history_selected_shown(&self) -> impl Iterator<Item = (usize, &Session)> {
        self.chats
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| {
                self.pages.history.selected.contains(&session.id) && self.history_matches(session)
            })
    }

    /// Filter the session list. Rows keep the session order (newest first).
    pub fn history_rows(&self) -> Vec<HistoryRow> {
        self.chats
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| self.history_matches(session))
            .map(|(index, session)| {
                let (tokens, cost, errors) = self.transcript_totals(session);
                let preview = self
                    .transcript_last_line(session)
                    .map(|(role, line)| {
                        let role = match role {
                            RoleKind::User => crate::i18n::tr("settings_a.bots_ui.you"),
                            RoleKind::Assistant => crate::i18n::tr("settings.agent"),
                            RoleKind::System => crate::i18n::tr("settings.system"),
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
                    selected: self.pages.history.selected.contains(&session.id),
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
    }

    pub fn history_cycle_workspace(&mut self) {
        let options = self.history_workspaces();
        self.pages.history.workspace = next_filter(self.pages.history.workspace.take(), &options);
    }

    pub fn history_cycle_model(&mut self) {
        let options = self.history_models();
        self.pages.history.model = next_filter(self.pages.history.model.take(), &options);
    }

    pub fn history_cycle_range(&mut self) {
        self.pages.history.range = self.pages.history.range.next();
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

    /// Open session `session_id` in the chat tab and close the page.
    pub fn history_open(&mut self, session_id: &str) {
        let Some(index) = self
            .chats
            .sessions
            .iter()
            .position(|session| session.id == session_id)
        else {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.session_no_longer_exists"));
            return;
        };
        self.select_session(index);
    }

    pub fn history_toggle_select(&mut self, session_id: &str) {
        if self.pages.history.selected.contains(session_id) {
            self.pages.history.selected.remove(session_id);
        } else {
            self.pages.history.selected.insert(session_id.to_owned());
        }
    }

    /// Select every currently visible row; when all are selected, clear them.
    pub fn history_select_all(&mut self) {
        let rows = self.history_rows();
        let all_selected = !rows.is_empty()
            && rows
                .iter()
                .all(|row| self.pages.history.selected.contains(&row.session_id));
        if all_selected {
            for row in &rows {
                self.pages.history.selected.remove(&row.session_id);
            }
        } else {
            for row in rows {
                self.pages.history.selected.insert(row.session_id);
            }
        }
    }

    pub fn history_clear_selection(&mut self) {
        self.pages.history.selected.clear();
    }

    /// Fork session `session_id` into a new session at the top of the list, keeping the source.
    pub fn history_fork(&mut self, session_id: &str) -> Option<String> {
        let mut source = self
            .chats
            .sessions
            .iter()
            .find(|session| session.id == session_id)?
            .clone();
        let Some(messages) = self.transcript(&source).map(std::borrow::Cow::into_owned) else {
            self.history_unreadable(&source.title);
            return None;
        };
        source.messages = messages;
        let serial = self.chats.next_serial();
        let fork_id = fresh_session_id(serial);
        let title = format!("{} (fork)", shorten(&source.title, 48));
        let fork = Session {
            id: fork_id.clone(),
            parent_id: Some(source.id.clone()),
            title: title.clone(),
            badge: source.badge,
            badge_color: source.badge_color,
            messages: source.messages,
            updated: now_secs(),
            unread: false,
        };
        self.chats.sessions.insert(0, fork);
        self.chats.active = self.chats.active.saturating_add(1);
        if let Some(meta) = self.pages.history.meta.get(session_id).cloned() {
            self.pages.history.meta.insert(fork_id, meta);
        }
        self.sync_open_tabs();
        self.pages.history.last_action = format!("Forked {title}");
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.forked_session_title",
            &[(
                "title",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&title)),
            )],
        ));
        self.save();
        Some(title)
    }

    pub fn history_delete(&mut self, session_id: &str) {
        let Some(index) = self
            .chats
            .sessions
            .iter()
            .position(|session| session.id == session_id)
        else {
            return;
        };
        self.delete_session_at(index);
        self.pages.history.selected.remove(session_id);
        self.pages.history.last_action = crate::i18n::tr_args(
            "state.msg.deleted_count_session",
            &[("count", crate::i18n::Arg::Str("1"))],
        );
    }

    /// Delete every selected session, newest-index first so indices stay valid.
    pub fn history_delete_selected(&mut self) -> usize {
        // Rows the filters hide stay: the button acts on what the page shows.
        let mut targets: Vec<usize> = self
            .history_selected_shown()
            .map(|(index, _)| index)
            .collect();
        targets.sort_unstable_by(|a, b| b.cmp(a));
        let count = targets.len();
        for (nth, index) in targets.into_iter().enumerate() {
            let id = self
                .chats
                .sessions
                .get(index)
                .map(|session| session.id.clone())
                .unwrap_or_default();
            self.delete_session_now(index, nth > 0);
            self.pages.history.selected.remove(&id);
        }
        let message = if count == 1 {
            crate::i18n::tr_args(
                "state.msg.deleted_count_session",
                &[(
                    "count",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                )],
            )
        } else {
            crate::i18n::tr_args(
                "a11y_i18n.plural.state.msg.deleted_count_sessions",
                &[(
                    "count",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                )],
            )
        };
        self.pages.history.last_action = message.clone();
        self.status = StatusMessage::info(message);
        count
    }

    fn history_unreadable(&mut self, title: &str) {
        self.status = StatusMessage::error(crate::i18n::tr_with(
            "korean.msg.the_transcript_of_could_not_be_read_back",
            &[("a1", &title)],
        ));
    }

    /// Export one session's transcript as Markdown under `<data dir>/exports/`.
    pub fn history_export(&mut self, session_id: &str) -> bool {
        let Some(session) = self
            .chats
            .sessions
            .iter()
            .find(|session| session.id == session_id)
        else {
            return false;
        };
        let path = self.host.data_dir.join(EXPORTS_DIR).join(format!(
            "{}-transcript.md",
            slug_for(&shareable_text(&session.title))
        ));
        let Some(body) = self
            .transcript(session)
            .map(|messages| shareable_text(&session_markdown(&session.title, &messages)))
        else {
            let title = session.title.clone();
            self.history_unreadable(&title);
            return false;
        };
        let shown = path.display().to_string();
        self.pages.history.last_action = format!("Exported {shown}");
        self.spawn_task(
            crate::i18n::tr_with("korean.msg.exporting_to", &[("shown", &shown)]),
            move || {
                path.parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| lumen_core::fsutil::write_atomic(&path, &body))
                    .map_err(|err| err.to_string())
            },
            move |s, written| match written {
                Ok(()) => {
                    s.status = StatusMessage::success(crate::i18n::tr_args(
                        "state.msg.exported_shown",
                        &[(
                            "shown",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                        )],
                    ));
                }
                Err(err) => {
                    s.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.export_failed_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ));
                }
            },
        );
        true
    }

    /// Whether the bulk-delete button is armed for its confirming second press.
    pub fn history_delete_selected_armed_state(&self) -> bool {
        self.pages
            .history
            .confirm_delete
            .is_some_and(|at| at.elapsed() < Duration::from_secs(6))
    }

    /// First press arms the bulk delete; a second press within six seconds deletes the selection.
    /// Returns true when the sessions were deleted.
    pub fn history_delete_selected_armed(&mut self) -> bool {
        if self.history_delete_selected_armed_state() {
            self.pages.history.confirm_delete = None;
            self.history_delete_selected();
            true
        } else {
            self.pages.history.confirm_delete = Some(Instant::now());
            self.pages.history.last_action = crate::i18n::tr("session.undo.press_again");
            false
        }
    }

    /// Export every selected session, one Markdown file each.
    pub fn history_export_selected(&mut self) -> usize {
        let dir = self.host.data_dir.join(EXPORTS_DIR);
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        let mut unreadable = None;
        for (_, session) in self.history_selected_shown() {
            match self.transcript(session) {
                Some(messages) => files.push((
                    dir.join(format!(
                        "{}-transcript.md",
                        slug_for(&shareable_text(&session.title))
                    )),
                    shareable_text(&session_markdown(&session.title, &messages)),
                )),
                None => unreadable = Some(session.title.clone()),
            }
        }
        if let Some(title) = unreadable {
            self.history_unreadable(&title);
            return 0;
        }
        if files.is_empty() {
            return 0;
        }
        let count = files.len();
        let dir_owned = dir.clone();
        self.spawn_task(
            crate::i18n::tr_with("korean.msg.exporting_sessions", &[("count", &count)]),
            move || {
                fs::create_dir_all(&dir_owned).map_err(|err| err.to_string())?;
                for (path, body) in &files {
                    lumen_core::fsutil::write_atomic(path, body.as_bytes())
                        .map_err(|err| err.to_string())?;
                }
                Ok::<usize, String>(count)
            },
            move |s, written| match written {
                Ok(n) => {
                    s.pages.history.last_action = format!("Exported {n} sessions");
                    s.status = StatusMessage::success(crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.exported_n_sessions",
                        &[("n", crate::i18n::Arg::Str(&crate::i18n::display_arg(&n)))],
                    ));
                }
                Err(err) => {
                    s.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.export_failed_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ));
                }
            },
        );
        count
    }
}

fn next_filter(current: Option<String>, options: &[String]) -> Option<String> {
    if options.is_empty() {
        return None;
    }
    match current {
        None => options.first().cloned(),
        Some(value) => {
            let at = options.iter().position(|option| *option == value);
            match at {
                Some(index) if index + 1 < options.len() => options.get(index + 1).cloned(),
                _ => None,
            }
        }
    }
}

fn shorten(text: &str, max: usize) -> String {
    lumen_core::textutil::ellipsize(text, max)
}

fn slug_for(title: &str) -> String {
    let slug: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "session".to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn session_markdown(title: &str, messages: &[Msg]) -> String {
    let mut out = format!("# {}\n\n", title);
    for msg in messages {
        let who = match msg.role {
            RoleKind::User => "User",
            RoleKind::Assistant => "Assistant",
            RoleKind::System => "System",
        };
        out.push_str(&format!("## {who}\n\n{}\n\n", msg.text));
    }
    out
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
        self.route_to_page(crate::pages::PageKind::History);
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
