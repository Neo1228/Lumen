//! External agent session history, usage overview and rate-limit state exposed to the UI.
//!
//! Reading is opt-in per source; preferences and caches live under Lumen's data directory. No
//! scanner or rate-limit call runs unless the user enabled that source or polling, and nothing
//! is uploaded.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use lumen_core::jobs::{Job, JobPoll};

use lumen_agent_history::{
    ProviderLimits, SearchHit, SearchIndex, SessionMeta, Source, SourcePrefs, UsageReport,
    fetch_claude_limits, fetch_codex_limits, load_prefs, load_transcript, read_claude_login,
    read_codex_login, refresh_index, resume_recipe, save_prefs, scan, scan_usage_cached,
};

use crate::State;
use lumen_common::host::home_dir;

/// How old a rate-limit reading gets before it is asked for again.
const LIMITS_POLL_SECS: u64 = 15 * 60;

/// UI state for the Usage & session history pane and Stats page.
#[derive(Default)]
pub(crate) struct AgentHistoryState {
    /// Overrides the user's home directory for tests.
    pub(crate) home: Option<PathBuf>,
    pub(crate) prefs: SourcePrefs,
    pub(crate) loaded: bool,
    pub(crate) sessions: Vec<SessionMeta>,
    pub(crate) index: Arc<SearchIndex>,
    pub(crate) usage: UsageReport,
    pub(crate) limits: Vec<ProviderLimits>,
    /// The rate-limit cache has been read into `limits`.
    limits_loaded: bool,
    /// A rate-limit request in flight on its own thread.
    limits_job: Option<Receiver<Vec<ProviderLimits>>>,
    limits_fetched: u64,
    /// The account folders the last request read.
    limits_logins: [Option<PathBuf>; 2],
    pub(crate) query: String,
    pub(crate) hits: Vec<SearchHit>,
    pub(crate) selected_source: Option<Source>,
    pub(crate) notice: String,
    /// The scan of the enabled sources running on a worker.
    scan: Option<Job<Scanned>>,
    /// A refresh was asked for while `scan` ran: its answer may predate the request.
    rescan: bool,
    /// The search running on a worker, with the text it searches for.
    search: Option<(String, Job<Vec<SearchHit>>)>,
    /// The index changed while `search` ran.
    search_stale: bool,
}

/// What one scan of the enabled sources produced.
struct Scanned {
    sessions: Vec<SessionMeta>,
    index: SearchIndex,
    usage: UsageReport,
}

impl State {
    fn agent_history_root(&self) -> Option<PathBuf> {
        self.fleet.agent_history.home.clone().or_else(home_dir)
    }

    /// Read external agent history below `home` instead of the user's own, for view tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_agent_history_home(&mut self, home: PathBuf) {
        self.fleet.agent_history.home = Some(home);
    }

    /// Enable or disable one external source. Enabling scans that source and refreshes the
    /// search index and usage rollup; disabling drops its rows and rebuilds from the rest.
    pub fn set_agent_history_source(&mut self, source: Source, enabled: bool) {
        let was_loaded = self.fleet.agent_history.loaded;
        self.agent_history_ensure_loaded();
        if !was_loaded {
            self.fleet.agent_history.prefs = load_prefs(&self.host.data_dir);
        }
        self.fleet.agent_history.prefs.set_enabled(source, enabled);
        let _ = save_prefs(&self.host.data_dir, &self.fleet.agent_history.prefs);
        if enabled {
            self.agent_history_refresh();
        } else {
            self.agent_history_drop_disabled();
            self.agent_history_refresh();
        }
    }

    /// Toggle rate-limit polling with the CLI's own credentials.
    pub fn set_agent_history_rate_polling(&mut self, enabled: bool) {
        self.agent_history_ensure_loaded();
        self.fleet.agent_history.prefs.rate_limit_polling = enabled;
        let _ = save_prefs(&self.host.data_dir, &self.fleet.agent_history.prefs);
        if enabled {
            self.refresh_agent_limits();
        } else {
            self.fleet.agent_history.limits.clear();
        }
    }

    pub(crate) fn agent_history_ensure_loaded(&mut self) {
        if self.fleet.agent_history.loaded {
            return;
        }
        self.fleet.agent_history.loaded = true;
        self.fleet.agent_history.prefs = load_prefs(&self.host.data_dir);
        self.fleet.agent_history.limits = read_limits_cache(&self.host.data_dir);
        if !self.fleet.agent_history.prefs.enabled.is_empty() {
            self.agent_history_refresh();
        }
    }

    /// Rescan enabled sources, refresh the bounded search index and usage rollups, on a worker.
    /// Asked for during a scan, another one follows it.
    pub fn agent_history_refresh(&mut self) {
        if self.fleet.agent_history.scan.is_some() {
            self.fleet.agent_history.rescan = true;
            return;
        }
        let Some(home) = self.agent_history_root() else {
            return;
        };
        let prefs = self.fleet.agent_history.prefs.clone();
        let data_dir = self.host.data_dir.clone();
        self.fleet.agent_history.notice = lumen_i18n::tr("chat_agents.history_cli.reading");
        self.fleet.agent_history.scan = Some(Job::spawn(lumen_i18n::inherit(move || {
            let limits = lumen_agent_history::ScanLimits::default();
            let sessions = scan(&home, &prefs, &limits);
            let index = refresh_index(&data_dir, &sessions, &limits);
            let usage = scan_usage_cached(&home, &data_dir, &prefs, &limits);
            Scanned {
                sessions,
                index,
                usage,
            }
        })));
    }

    /// Whether a scan or a search of the agents' history is running.
    #[must_use]
    pub const fn agent_history_busy(&self) -> bool {
        self.fleet.agent_history.scan.is_some() || self.fleet.agent_history.search.is_some()
    }

    /// Take the results of a finished scan or search. True when the screen needs a redraw.
    pub(crate) fn poll_agent_history(&mut self) -> bool {
        let mut changed = false;
        if let Some(job) = &self.fleet.agent_history.scan {
            let done = match job.poll() {
                JobPoll::Pending => None,
                JobPoll::Done(scanned) => Some(Some(scanned)),
                JobPoll::Lost => Some(None),
            };
            if let Some(scanned) = done {
                changed = true;
                let history = &mut self.fleet.agent_history;
                history.scan = None;
                if history.notice == lumen_i18n::tr("chat_agents.history_cli.reading") {
                    history.notice.clear();
                }
                if let Some(scanned) = scanned {
                    history.sessions = scanned.sessions;
                    history.index = Arc::new(scanned.index);
                    history.usage = scanned.usage;
                    history.search_stale = true;
                    // A source may have been turned off while the scan read it.
                    self.agent_history_drop_disabled();
                }
                if std::mem::take(&mut self.fleet.agent_history.rescan) {
                    self.agent_history_refresh();
                }
                if self.fleet.agent_history.search.is_none() {
                    self.agent_history_search();
                }
            }
        }
        if let Some((asked, job)) = &self.fleet.agent_history.search {
            let done = match job.poll() {
                JobPoll::Pending => None,
                JobPoll::Done(hits) => Some(Some((asked.clone(), hits))),
                JobPoll::Lost => Some(None),
            };
            if let Some(found) = done {
                changed = true;
                let history = &mut self.fleet.agent_history;
                history.search = None;
                match found {
                    // An answer for older text or an older index is never shown.
                    Some((asked, _)) if asked != history.query || history.search_stale => {
                        self.agent_history_search();
                    }
                    Some((_, hits)) => {
                        history.hits = hits;
                        self.agent_history_drop_disabled();
                    }
                    None => {}
                }
            }
        }
        changed
    }

    fn agent_history_drop_disabled(&mut self) {
        let history = &mut self.fleet.agent_history;
        let prefs = &history.prefs;
        history.sessions.retain(|meta| prefs.allows(meta.source));
        history.hits.retain(|hit| prefs.allows(hit.source));
        history
            .usage
            .providers
            .retain(|provider| prefs.allows(provider.source));
    }

    /// Search the index for the current text on a worker. One search runs at a time; the poll
    /// starts the next when the text or the index changed meanwhile.
    fn agent_history_search(&mut self) {
        let history = &mut self.fleet.agent_history;
        if history.query.trim().is_empty() {
            history.hits.clear();
            return;
        }
        if history.search.is_some() {
            return;
        }
        history.search_stale = false;
        let query = history.query.clone();
        let index = Arc::clone(&history.index);
        let asked = query.clone();
        history.search = Some((asked, Job::spawn(move || index.search(&query, 24))));
    }

    /// Set the search text; the hits follow when the search finishes.
    pub fn set_agent_history_query(&mut self, query: String) {
        self.agent_history_ensure_loaded();
        self.fleet.agent_history.query = query;
        self.agent_history_search();
    }

    /// Load preferences and scan opted-in sources when the Usage pane or Stats page opens.
    pub fn open_agent_history(&mut self) {
        self.agent_history_ensure_loaded();
    }

    pub fn agent_history_prefs(&self) -> &SourcePrefs {
        &self.fleet.agent_history.prefs
    }

    pub fn agent_history_sessions(&self) -> &[SessionMeta] {
        &self.fleet.agent_history.sessions
    }

    #[cfg(test)]
    pub fn agent_history_hits(&self) -> &[SearchHit] {
        &self.fleet.agent_history.hits
    }

    pub fn agent_history_usage(&self) -> &UsageReport {
        &self.fleet.agent_history.usage
    }

    pub fn agent_history_limits(&self) -> &[ProviderLimits] {
        &self.fleet.agent_history.limits
    }

    pub fn agent_history_notice(&self) -> &str {
        &self.fleet.agent_history.notice
    }

    /// Ask the providers for their rate limits on a worker thread (only while polling is
    /// enabled); the tick picks the answer up.
    pub fn refresh_agent_limits(&mut self) {
        if !self.fleet.agent_history.prefs.rate_limit_polling
            || self.fleet.agent_history.limits_job.is_some()
        {
            return;
        }
        let Some(home) = self.agent_history_root() else {
            return;
        };
        let now = lumen_core::timeutil::now_secs();
        let data_dir = self.host.data_dir.clone();
        self.cli_accounts_ensure_loaded();
        let logins = self.agent_logins();
        self.fleet.agent_history.limits_logins = logins.clone();
        // Test homes stand for the whole machine: its Keychain is not read.
        let keychain = !cfg!(any(test, feature = "test-support"));
        let claude_missing = lumen_i18n::tr("chat_agents.usage.claude_no_login");
        let codex_missing = lumen_i18n::tr("chat_agents.usage.codex_no_login");
        // Unbounded: one result per fetch.
        let (sender, receiver) = std::sync::mpsc::channel();
        self.fleet.agent_history.limits_fetched = now;
        self.fleet.agent_history.limits_job = Some(receiver);
        std::thread::spawn(move || {
            let http = lumen_agent_history::ProductionHttp::new();
            let mut limits = Vec::new();
            let [claude_dir, codex_dir] = logins;
            let lookup = |service: &str| {
                keychain
                    .then(|| lumen_agent_history::keychain_password(service))
                    .flatten()
            };
            // A CLI that was never set up gets no row; a set-up one without a login says why.
            match read_claude_login(&home, claude_dir.as_deref(), &lookup) {
                Ok(creds) => limits.push(fetch_claude_limits(&http, &creds, now)),
                Err(_) if claude_dir.is_some() || home.join(".claude").is_dir() => {
                    limits.push(ProviderLimits::unavailable(
                        "claude",
                        "missing-credentials",
                        &claude_missing,
                        now,
                    ));
                }
                Err(_) => {}
            }
            let codex_home = codex_dir.unwrap_or_else(|| home.join(".codex"));
            match read_codex_login(&codex_home) {
                Ok(creds) => limits.push(fetch_codex_limits(&http, &creds, now)),
                Err(_) if codex_home.is_dir() => limits.push(ProviderLimits::unavailable(
                    "codex",
                    "missing-credentials",
                    &codex_missing,
                    now,
                )),
                Err(_) => {}
            }
            let _ = write_limits_cache(&data_dir, &limits);
            let _ = sender.send(limits);
        });
    }

    /// The login folders of the Claude and Codex accounts in use: the managed account chosen in
    /// Settings, else the folder the environment names, else the CLI's own default.
    fn agent_logins(&self) -> [Option<PathBuf>; 2] {
        ["claude", "codex"].map(|agent| {
            let name = lumen_agents::spec(agent).and_then(|spec| spec.home_env);
            let inherited = (!cfg!(any(test, feature = "test-support")))
                .then(|| name.and_then(|name| lumen_common::proc::login_env::var(name).ok()))
                .flatten();
            self.cli_account_dir(agent)
                .or_else(|| inherited.filter(|dir| !dir.is_empty()).map(PathBuf::from))
        })
    }

    /// Whether a rate-limit request is in flight.
    #[must_use]
    pub const fn agent_limits_refreshing(&self) -> bool {
        self.fleet.agent_history.limits_job.is_some()
    }

    /// Load the cached reading, collect a finished request and start one when the reading is
    /// old. True when the screen needs a redraw.
    pub(crate) fn agent_limits_tick(&mut self) -> bool {
        if self.host.scene_fixed {
            return false;
        }
        if !self.fleet.agent_history.limits_loaded {
            self.fleet.agent_history.limits_loaded = true;
            if !self.fleet.agent_history.loaded {
                self.fleet.agent_history.prefs = load_prefs(&self.host.data_dir);
                self.fleet.agent_history.limits = read_limits_cache(&self.host.data_dir);
            }
            self.fleet.agent_history.limits_fetched = self
                .fleet
                .agent_history
                .limits
                .iter()
                .map(|limits| limits.updated_at)
                .max()
                .unwrap_or(0);
            return !self.fleet.agent_history.limits.is_empty();
        }
        if let Some(job) = &self.fleet.agent_history.limits_job {
            return match job.try_recv() {
                Ok(limits) => {
                    self.fleet.agent_history.limits = limits;
                    self.fleet.agent_history.limits_job = None;
                    true
                }
                Err(TryRecvError::Empty) => false,
                Err(TryRecvError::Disconnected) => {
                    self.fleet.agent_history.limits_job = None;
                    true
                }
            };
        }
        let mut due = self.fleet.agent_history.limits_fetched + LIMITS_POLL_SECS;
        // Another account was chosen: its figures replace the old ones at once.
        if self.fleet.agent_history.limits_fetched > 0
            && self.fleet.agent_history.prefs.rate_limit_polling
            && self.fleet.agent_history.limits_logins != self.agent_logins()
        {
            due = 0;
        }
        if self.fleet.agent_history.prefs.rate_limit_polling
            && lumen_core::timeutil::now_secs() >= due
        {
            self.refresh_agent_limits();
            return true;
        }
        false
    }

    /// Fixed readings for the sidebar scene.
    pub(crate) fn seed_scene_usage(&mut self, now: u64) {
        self.fleet.agent_history.loaded = true;
        self.fleet.agent_history.limits = [("claude", 59.0), ("codex", 33.0), ("gemini", 21.0)]
            .into_iter()
            .map(|(provider, used_percent)| ProviderLimits {
                provider: provider.to_owned(),
                windows: vec![lumen_agent_history::RateWindow {
                    id: "five_hour".to_owned(),
                    name: "5h".to_owned(),
                    used_percent,
                    window_minutes: Some(300),
                    resets_at: None,
                }],
                updated_at: now,
                status: "ok".to_owned(),
                ..ProviderLimits::default()
            })
            .collect();
    }

    /// Status-bar chip data for the first provider with a reading.
    pub fn agent_history_chip(&self) -> Option<lumen_agent_history::RateChip> {
        self.fleet
            .agent_history
            .limits
            .iter()
            .find(|limits| limits.status == "ok")
            .map(ProviderLimits::chip)
    }

    /// Copy the resume command for a listed session.
    pub fn copy_agent_session_resume(&mut self, index: usize) -> bool {
        let Some(meta) = self.fleet.agent_history.sessions.get(index).cloned() else {
            return false;
        };
        let command = resume_recipe(&meta).display_command();
        if self.host.clipboard.set_text(&command) {
            self.fleet.agent_history.notice = format!("Copied: {command}");
            true
        } else {
            false
        }
    }

    /// Resume a listed session in a terminal tab with the CLI's own resume arguments.
    pub fn resume_agent_history_session(&mut self, index: usize) -> bool {
        let Some(meta) = self.fleet.agent_history.sessions.get(index).cloned() else {
            return false;
        };
        // Claude and Codex are launched like any agent tab: with the permission preference, a
        // Resume after restart and a place "Send to agent" can find.
        let agent = match meta.source {
            Source::Claude => Some("claude"),
            Source::Codex => Some("codex"),
            _ => None,
        };
        if let Some(agent) = agent {
            // The tab belongs to the workspace the conversation ran in.
            if let Some(folder) = meta.cwd.as_deref().filter(|path| path.is_dir()) {
                let folder = lumen_common::paths::canonicalize(folder)
                    .unwrap_or_else(|_| folder.to_path_buf());
                if folder != lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_default() {
                    self.set_workspace(&folder);
                    if lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_default() != folder
                    {
                        return false;
                    }
                }
            }
            return self.resume_agent_session(agent, &meta.id);
        }
        let recipe = resume_recipe(&meta);
        let cwd = recipe
            .cwd
            .as_ref()
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .unwrap_or_else(|| self.ws.cwd.clone());
        match self.open_terminal_program_in(
            &cwd,
            &recipe.program,
            &recipe.args,
            &recipe.env,
            &meta.title,
        ) {
            Ok(()) => true,
            Err(_) => {
                self.fleet.agent_history.notice =
                    lumen_i18n::tr_with("korean.msg.could_not_start", &[("a1", &recipe.program)]);
                false
            }
        }
    }

    /// Import a listed session's transcript into a new Lumen chat tab.
    pub fn import_agent_session(&mut self, index: usize) -> bool {
        let Some(meta) = self.fleet.agent_history.sessions.get(index).cloned() else {
            return false;
        };
        let limits = lumen_agent_history::ScanLimits::default();
        let Some(imported) = load_transcript(&meta, &limits) else {
            self.fleet.agent_history.notice =
                lumen_i18n::tr("korean.msg.this_session_has_no_readable_transcript");
            return false;
        };
        if imported.messages.is_empty() {
            self.fleet.agent_history.notice =
                lumen_i18n::tr("korean.msg.this_session_has_no_messages_to_import");
            return false;
        }
        self.new_session();
        let updated = lumen_core::timeutil::now_secs();
        if let Some(session) = self.active_session_mut() {
            session.title = meta.title.clone();
            session.messages = imported.messages;
            session.updated = updated;
        }
        // Claude and Codex chats resume the listed session itself on the next turn.
        let bound = match meta.source {
            Source::Claude => lumen_agents::spec("claude"),
            Source::Codex => lumen_agents::spec("codex"),
            _ => None,
        }
        .and_then(|spec| spec.chat_provider);
        let chat = self
            .active_session()
            .map(|session| (session.id.clone(), session.messages.len()));
        if let (Some(provider), Some((chat, history_len))) = (bound, chat) {
            self.bind_chat_to_agent(&chat, provider, &meta.id, history_len);
        }
        self.save();
        self.fleet.agent_history.notice = lumen_i18n::tr_with(
            "korean.msg.imported_into_a_new_chat",
            &[("a1", &meta.title)],
        );
        true
    }

    /// Seed state from an explicit home + data dir for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn agent_history_test_home(&mut self, home: PathBuf) {
        self.fleet.agent_history.home = Some(home);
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
