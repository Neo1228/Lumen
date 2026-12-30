//! Session history page, agent CLI mode: browse and search the sessions the external agent CLIs
//! (Claude, Codex, OpenCode, Gemini, Copilot, Cursor) keep on disk, then resume, import or copy
//! the resume command. Reading is opt-in per source in Settings, Usage & history.

use lumen_agent_history::{SessionMeta, Source};

use crate::State;

/// Most rows the page lists at once.
const MAX_ROWS: usize = 200;

/// One row of the agent CLI sessions list.
#[derive(Clone, Debug, PartialEq)]
pub struct CliSessionRow {
    /// Index into the scanned sessions, for the resume, import and copy actions.
    pub index: usize,
    pub source: Source,
    pub title: String,
    pub cwd: String,
    pub model: String,
    pub updated: u64,
    pub tokens: u64,
    pub messages: usize,
    /// Matching snippet when a search is active; empty otherwise.
    pub preview: String,
}

impl State {
    /// Whether the History page lists agent CLI sessions instead of Lumen chats.
    pub fn history_cli_mode(&self) -> bool {
        self.pages.history.cli
    }

    pub fn set_history_cli_mode(&mut self, on: bool) {
        if self.pages.history.cli == on {
            return;
        }
        self.pages.history.cli = on;
        if on {
            self.agent_history_ensure_loaded();
        }
    }

    /// Sources the user opted into reading.
    pub fn history_cli_enabled_sources(&self) -> Vec<Source> {
        Source::ALL
            .into_iter()
            .filter(|source| self.fleet.agent_history.prefs.allows(*source))
            .collect()
    }

    /// Resume session `index` in a terminal tab and leave the page.
    pub fn history_cli_resume(&mut self, index: usize) -> bool {
        let ok = self.resume_agent_history_session(index);
        if ok {
            self.close_page();
        }
        ok
    }

    /// Import session `index` into a new chat and leave the page.
    pub fn history_cli_import(&mut self, index: usize) -> bool {
        let ok = self.import_agent_session(index);
        if ok {
            self.close_page();
        }
        ok
    }

    /// Rescan the enabled sources now.
    pub fn history_cli_refresh(&mut self) {
        self.agent_history_ensure_loaded();
        self.agent_history_refresh();
    }

    /// Cycle the source filter: all, then each enabled source.
    pub fn history_cli_cycle_source(&mut self) {
        let enabled = self.history_cli_enabled_sources();
        let next = match self.fleet.agent_history.selected_source {
            None => enabled.first().copied(),
            Some(current) => enabled
                .iter()
                .position(|source| *source == current)
                .and_then(|at| enabled.get(at + 1))
                .copied(),
        };
        self.fleet.agent_history.selected_source = next;
    }

    pub fn history_cli_source(&self) -> Option<Source> {
        self.fleet.agent_history.selected_source
    }

    /// Rows for the page: search hits while a query is typed, otherwise every scanned session,
    /// newest first. Honors the source filter.
    pub fn history_cli_rows(&self) -> Vec<CliSessionRow> {
        let sessions = &self.fleet.agent_history.sessions;
        let filter = self.fleet.agent_history.selected_source;
        let row = |index: usize, meta: &SessionMeta, preview: String| CliSessionRow {
            index,
            source: meta.source,
            title: meta.title.clone(),
            cwd: meta
                .cwd
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            model: meta.model.clone(),
            updated: meta.updated,
            tokens: meta.tokens,
            messages: meta.message_count,
            preview,
        };
        if self.fleet.agent_history.query.trim().is_empty() {
            let mut rows: Vec<CliSessionRow> = sessions
                .iter()
                .enumerate()
                .filter(|(_, meta)| filter.is_none_or(|source| meta.source == source))
                .map(|(index, meta)| row(index, meta, String::new()))
                .collect();
            rows.sort_by_key(|row| std::cmp::Reverse(row.updated));
            rows.truncate(MAX_ROWS);
            return rows;
        }
        self.fleet
            .agent_history
            .hits
            .iter()
            .filter(|hit| filter.is_none_or(|source| hit.source == source))
            .filter_map(|hit| {
                let index = sessions
                    .iter()
                    .position(|meta| meta.source == hit.source && meta.id == hit.session_id)?;
                sessions
                    .get(index)
                    .map(|meta| row(index, meta, hit.preview.clone()))
            })
            .collect()
    }
}
