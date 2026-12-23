//! External agent session history, usage overview and rate-limit state exposed to the UI.
//!
//! Reading is opt-in per source; preferences and caches live under Lumen's data directory. No
//! scanner or rate-limit call runs unless the user enabled that source or polling, and nothing
//! is uploaded.

use std::path::PathBuf;

use lumen_agent_history::{
    ProviderLimits, SearchHit, SearchIndex, SessionMeta, Source, SourcePrefs, UsageReport,
    fetch_claude_limits, fetch_codex_limits, load_prefs, load_transcript, read_claude_credentials,
    read_codex_credentials, refresh_index, resume_recipe, save_prefs, scan, scan_usage_cached,
};

use crate::State;
use crate::util::home_dir;

/// UI state for the Usage & session history pane and Stats page.
#[derive(Default)]
pub(crate) struct AgentHistoryState {
    /// Overrides the user's home directory for tests.
    pub(crate) home: Option<PathBuf>,
    pub(crate) prefs: SourcePrefs,
    pub(crate) loaded: bool,
    pub(crate) sessions: Vec<SessionMeta>,
    pub(crate) index: SearchIndex,
    pub(crate) usage: UsageReport,
    pub(crate) limits: Vec<ProviderLimits>,
    pub(crate) query: String,
    pub(crate) hits: Vec<SearchHit>,
    pub(crate) selected_source: Option<Source>,
    pub(crate) notice: String,
}

impl State {
    fn agent_history_root(&self) -> Option<PathBuf> {
        self.agent_history.home.clone().or_else(home_dir)
    }

    /// Enable or disable one external source. Enabling scans that source and refreshes the
    /// search index and usage rollup; disabling drops its rows and rebuilds from the rest.
    pub fn set_agent_history_source(&mut self, source: Source, enabled: bool) {
        let was_loaded = self.agent_history.loaded;
        self.agent_history_ensure_loaded();
        if !was_loaded {
            self.agent_history.prefs = load_prefs(&self.data_dir);
        }
        self.agent_history.prefs.set_enabled(source, enabled);
        let _ = save_prefs(&self.data_dir, &self.agent_history.prefs);
        if enabled {
            self.agent_history_refresh();
        } else {
            self.agent_history
                .sessions
                .retain(|meta| meta.source != source);
            self.agent_history
                .usage
                .providers
                .retain(|provider| provider.source != source);
            self.agent_history_refresh();
        }
    }

    /// Toggle rate-limit polling with the CLI's own credentials.
    pub fn set_agent_history_rate_polling(&mut self, enabled: bool) {
        self.agent_history_ensure_loaded();
        self.agent_history.prefs.rate_limit_polling = enabled;
        let _ = save_prefs(&self.data_dir, &self.agent_history.prefs);
        if enabled {
            self.refresh_agent_limits();
        } else {
            self.agent_history.limits.clear();
        }
    }

    pub(crate) fn agent_history_ensure_loaded(&mut self) {
        if self.agent_history.loaded {
            return;
        }
        self.agent_history.loaded = true;
        self.agent_history.prefs = load_prefs(&self.data_dir);
        self.agent_history.limits = read_limits_cache(&self.data_dir);
        if !self.agent_history.prefs.enabled.is_empty() {
            self.agent_history_refresh();
        }
    }

    /// Rescan enabled sources, refresh the bounded search index and usage rollups.
    pub fn agent_history_refresh(&mut self) {
        let Some(home) = self.agent_history_root() else {
            return;
        };
        let limits = lumen_agent_history::ScanLimits::default();
        let prefs = self.agent_history.prefs.clone();
        let sessions = scan(&home, &prefs, &limits);
        let index = refresh_index(&home, &self.data_dir, &sessions, &limits);
        let _ = lumen_agent_history::save_index(&self.data_dir, &index);
        let usage = scan_usage_cached(&home, &self.data_dir, &prefs, &limits);
        self.agent_history.sessions = sessions;
        self.agent_history.index = index;
        self.agent_history.usage = usage;
        self.agent_history_recompute_hits();
    }

    fn agent_history_recompute_hits(&mut self) {
        self.agent_history.hits = self
            .agent_history
            .index
            .search(&self.agent_history.query, 24);
    }

    /// Set the search text and refresh hits from the index.
    pub fn set_agent_history_query(&mut self, query: String) {
        self.agent_history_ensure_loaded();
        self.agent_history.query = query;
        self.agent_history_recompute_hits();
    }

    pub fn agent_history_query(&self) -> &str {
        &self.agent_history.query
    }

    /// Load preferences and scan opted-in sources when the Usage pane or Stats page opens.
    pub fn open_agent_history(&mut self) {
        self.agent_history_ensure_loaded();
    }

    pub fn agent_history_prefs(&self) -> &SourcePrefs {
        &self.agent_history.prefs
    }

    pub fn agent_history_sessions(&self) -> &[SessionMeta] {
        &self.agent_history.sessions
    }

    pub fn agent_history_hits(&self) -> &[SearchHit] {
        &self.agent_history.hits
    }

    pub fn agent_history_usage(&self) -> &UsageReport {
        &self.agent_history.usage
    }

    pub fn agent_history_limits(&self) -> &[ProviderLimits] {
        &self.agent_history.limits
    }

    pub fn agent_history_notice(&self) -> &str {
        &self.agent_history.notice
    }

    pub fn agent_history_selected_source(&self) -> Option<Source> {
        self.agent_history.selected_source
    }

    pub fn select_agent_history_source(&mut self, source: Option<Source>) {
        self.agent_history.selected_source = source;
    }

    /// Read provider rate limits now (blocking HTTP; only when polling is enabled).
    pub fn refresh_agent_limits(&mut self) {
        if !self.agent_history.prefs.rate_limit_polling {
            return;
        }
        let Some(home) = self.agent_history_root() else {
            return;
        };
        let now = lumen_core::timeutil::now_secs();
        let http = lumen_agent_history::ProductionHttp::new();
        let mut limits = Vec::new();
        if let Ok(creds) = read_claude_credentials(&home) {
            limits.push(fetch_claude_limits(&http, &creds, now));
        }
        if let Ok(creds) = read_codex_credentials(&home) {
            limits.push(fetch_codex_limits(&http, &creds, now));
        }
        let _ = write_limits_cache(&self.data_dir, &limits);
        self.agent_history.limits = limits;
    }

    /// Status-bar chip data for the first provider with a reading.
    pub fn agent_history_chip(&self) -> Option<lumen_agent_history::RateChip> {
        self.agent_history
            .limits
            .iter()
            .find(|limits| limits.status == "ok")
            .map(ProviderLimits::chip)
    }

    /// Copy the resume command for a listed session.
    pub fn copy_agent_session_resume(&mut self, index: usize) -> bool {
        let Some(meta) = self.agent_history.sessions.get(index).cloned() else {
            return false;
        };
        let command = resume_recipe(&meta).display_command();
        if self.clipboard.set_text(&command) {
            self.agent_history.notice = format!("Copied: {command}");
            true
        } else {
            false
        }
    }

    /// Resume a listed session in a terminal tab with the CLI's own resume arguments.
    pub fn resume_agent_history_session(&mut self, index: usize) -> bool {
        let Some(meta) = self.agent_history.sessions.get(index).cloned() else {
            return false;
        };
        let recipe = resume_recipe(&meta);
        let cwd = recipe
            .cwd
            .as_ref()
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .unwrap_or_else(|| self.cwd.clone());
        match self.open_terminal_program_in(
            &cwd,
            &recipe.program,
            &recipe.args,
            &recipe.env,
            &meta.title,
        ) {
            Ok(()) => true,
            Err(_) => {
                self.agent_history.notice =
                    crate::i18n::tr_with("korean.msg.could_not_start", &[("a1", &recipe.program)]);
                false
            }
        }
    }

    /// Import a listed session's transcript into a new Lumen chat tab.
    pub fn import_agent_session(&mut self, index: usize) -> bool {
        let Some(meta) = self.agent_history.sessions.get(index).cloned() else {
            return false;
        };
        let limits = lumen_agent_history::ScanLimits::default();
        let Some(imported) = load_transcript(&meta, &limits) else {
            self.agent_history.notice =
                crate::i18n::tr("korean.msg.this_session_has_no_readable_transcript");
            return false;
        };
        if imported.messages.is_empty() {
            self.agent_history.notice =
                crate::i18n::tr("korean.msg.this_session_has_no_messages_to_import");
            return false;
        }
        self.new_session();
        let updated = lumen_core::timeutil::now_secs();
        if let Some(session) = self.active_session_mut() {
            session.title = meta.title.clone();
            session.messages = imported.messages;
            session.updated = updated;
        }
        self.save();
        self.agent_history.notice = crate::i18n::tr_with(
            "korean.msg.imported_into_a_new_chat",
            &[("a1", &meta.title)],
        );
        true
    }

    /// Seed state from an explicit home + data dir for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn agent_history_test_home(&mut self, home: PathBuf) {
        self.agent_history.home = Some(home);
    }
}

fn limits_cache_path(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("usage-cache").join("rate-limits.json")
}

fn read_limits_cache(data_dir: &std::path::Path) -> Vec<ProviderLimits> {
    let Ok(text) = std::fs::read_to_string(limits_cache_path(data_dir)) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn write_limits_cache(
    data_dir: &std::path::Path,
    limits: &[ProviderLimits],
) -> std::io::Result<()> {
    let path = limits_cache_path(data_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_vec(limits)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    lumen_core::fsutil::write_private(&path, body)
}
