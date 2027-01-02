//! Building a [`State`], its window constants and the accessors most concerns share.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use lumen_common::host::home_dir;
use lumen_common::paths::tilde_display;
use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::timeutil::now_secs;
use lumen_provider::{ModelSpec, ProviderRegistry};

use crate::groups::*;
use crate::headless_run::HeadlessRun;
use crate::model::{NEW_SESSION_TITLE, Session};
use crate::persist::PersistState;
use crate::seed_data::seed_sample_data;
use crate::types::{FocusArea, PickerKind};
use crate::{
    State, StatusMessage, bots_ui, connections, forge_pages, i18n, pages, persist, platform,
    settings, view_jobs,
};

pub const DEFAULT_SIZE: (f32, f32) = (1568.0, 1005.0);

pub const SETTINGS_TAB: &str = "__settings__";

pub const INBOX_TAB: &str = "__inbox__";

pub const TASKS_TAB: &str = "__tasks__";

pub const PULL_REQUEST_TAB: &str = "__pull_request__";

/// A smooth scroll from `from` to `to` over `duration` seconds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScrollGlide {
    pub(crate) from: f32,
    pub(crate) to: f32,
    pub(crate) start: Instant,
    pub(crate) duration: f32,
}

impl ScrollGlide {
    /// Position at `now`, eased over 200 ms in and out; `None` once finished.
    pub(crate) fn step(self, now: Instant) -> (f32, bool) {
        let elapsed = now.saturating_duration_since(self.start).as_secs_f32();
        let t = if self.duration <= 0.0 {
            1.0
        } else {
            (elapsed / self.duration).clamp(0.0, 1.0)
        };
        let eased = ease_in_out(t);
        let value = self.from + (self.to - self.from) * eased;
        (value, t >= 1.0)
    }
}

/// `cubic-bezier(0.4, 0, 0.2, 1)` (the 200 ms ease-in-out of programmatic scrolls).
fn ease_in_out(t: f32) -> f32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    let bezier = |a: f32, b: f32, s: f32| {
        let inv = 1.0 - s;
        3.0 * inv * inv * s * a + 3.0 * inv * s * s * b + s * s * s
    };
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if bezier(0.4, 0.2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier(0.0, 1.0, 0.5 * (lo + hi)).clamp(0.0, 1.0)
}

/// Make every MCP connection of this process send the stored sign-in of its server, for a
/// headless process that serves MCP without opening a `State` (`lumen mcp proxy`).
pub fn install_mcp_token_source(data_dir: PathBuf) {
    settings::install_token_source(data_dir);
}

/// Lower-crate error or reason text in the UI language, for a field a view shows directly.
/// The stored text stays English.
#[must_use]
pub fn localized_error(raw: &str) -> String {
    lumen_i18n::error_text::localize(raw)
}

/// A summary for diagnostics: `State` owns threads, channels and a PTY that have no useful `Debug`.
impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("sessions", &self.chats.sessions.len())
            .field("active", &self.chats.active)
            .field("busy", &self.busy())
            .field("status", &self.status)
            .field("cwd", &self.ws.cwd)
            .field("agents", &self.fleet.agents.len())
            .finish_non_exhaustive()
    }
}

pub(crate) fn sample_data_flag_enabled(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|value| value.trim().to_ascii_lowercase())
            .as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

pub fn default_data_dir() -> PathBuf {
    lumen_provider::lumen_data_dir()
}

impl State {
    /// The desktop app's state over the default data dir, with saves coalesced and written from `tick`
    /// (and on drop) instead of synchronously at every request.
    pub fn desktop() -> Self {
        let data_dir = default_data_dir();
        // Before the first language lookup: the OS probe is a process spawn.
        if !platform::launched_headless() {
            i18n::seed_os_language(&data_dir);
            view_jobs::enable();
        }
        let mut state = Self::desktop_in(data_dir, None, false);
        // Snapshot, tree and script runs are tools, not an app instance: no endpoint, no crash
        // dialog, no consumed install record.
        if !platform::launched_headless() {
            // Someone is at the window: a card waits for them.
            state
                .chat
                .approval
                .gate
                .attended
                .store(true, std::sync::atomic::Ordering::Relaxed);
            state.app.settings_ui.watch_os();
            state.adopt_launch_folder();
            state.start_platform_services(true);
            state.mobile_arm_restore();
            state.agent_updates_arm();
            // Installed agent CLIs are listed the first time a menu asks for them.
            state.refresh_agent_clis();
            lumen_editor::editor::set_safety_root(
                state.host.data_dir.join(crate::editor::recovery::DIR),
            );
            state.offer_recovery();
        }
        state
    }

    /// [`State::desktop`] over an explicit data directory and, when given, workspace, so a
    /// hermetic run (the scene determinism tests) never reads or writes the user's data nor
    /// scans the directory it was started from. `seed_data` fills a first run with the seeded
    /// sessions the way `LUMEN_SEED_DATA=1` does; the variable still applies too.
    pub fn desktop_in(data_dir: PathBuf, workspace: Option<PathBuf>, seed_data: bool) -> Self {
        let mut state = Self::open(data_dir, false, seed_data, workspace);
        state.store.save_debounce = persist::SAVE_DEBOUNCE;
        // Only the desktop app starts language servers by itself.
        state.code.tools.lsp_auto = true;
        state.enable_nav_scans();
        state.arm_first_run_onboarding();
        state
    }

    /// Whether this process is the one that runs the data directory's background services.
    pub(crate) fn runs_background_services(&self) -> bool {
        self.automation.bots.runs_services()
    }

    /// Enable or disable external queues (CLI queue, companion approvals, and
    /// scheduled automations) while ticking this state. Headless one-shot CLI
    /// runs disable it so they never consume desktop work.
    pub fn set_external_polling(&mut self, enabled: bool) {
        self.host.external.enabled = enabled;
        // The daemon asks for this and may run connectors; a one-shot command gives it up.
        self.automation.bots.set_background(enabled);
    }

    /// Mark this state as a headless writer that only persists sessions. Its saves merge
    /// into the shared store instead of replacing desktop settings, drafts and tabs.
    pub fn set_session_only_writer(&mut self, enabled: bool) {
        self.store.session_only_writer = enabled;
    }

    /// The window's state without its services, for tests. A process that is not the desktop app
    /// opens [`State::headless`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn new_with_data_dir(data_dir: PathBuf) -> Self {
        Self::open(data_dir, false, false, None)
    }

    /// Opens the store in `data_dir` for a headless run (CLI, SSH remote, daemon). Same sessions
    /// and saved settings as the desktop app, but desktop-only startup is skipped: no file-tree
    /// scan or git status job, no terminal restore, no notes/draft/viewer restore, and tick skips
    /// the desktop panels (workspace footer, notes, pet). Those jobs would otherwise delay the
    /// first prompt.
    ///
    /// `run` is not optional: whoever opens a state says whether it starts agents.
    pub fn headless(data_dir: PathBuf, run: HeadlessRun) -> Self {
        let mut state = Self::open(data_dir, true, false, None);
        state.chat.starts_agents = run == HeadlessRun::Agents;
        state
    }

    /// [`State::headless`] for tests, with agents.
    #[cfg(any(test, feature = "test-support"))]
    pub fn headless_with_data_dir(data_dir: PathBuf) -> Self {
        Self::headless(data_dir, HeadlessRun::Agents)
    }

    /// Nobody can answer a card for now: what the `deny` policy still leaves to a person, a
    /// question or a plan review, is refused at once instead of after minutes.
    pub fn set_unattended(&mut self, unattended: bool) {
        self.chat.unattended = unattended;
    }

    fn open(
        data_dir: PathBuf,
        headless: bool,
        seed_data: bool,
        workspace: Option<PathBuf>,
    ) -> Self {
        let mut state = Self::blank(data_dir);
        lumen_platform::logging::startup_mark("state_blank");
        state.install_integration_credentials();
        state.install_worktree_env();
        if let Some(workspace) = workspace {
            state.ws.cwd = workspace;
        }
        state.host.headless = headless;
        // No store, readable or not: this data folder was never used.
        let used = state.store.path.exists() || state.store.log_path.exists();
        state.host.new_install = !used || state.new_install_marker().exists();
        if !state.load() {
            state.seed_first_run(seed_data);
        }
        lumen_platform::logging::startup_mark("state_loaded");
        state.finish_startup();
        lumen_platform::logging::startup_mark("state_finished");
        state.sync_agent_tools();
        if !headless {
            // Snapshot and script runs of the app are tools: they start no connectors.
            state
                .automation
                .bots
                .set_background(!platform::launched_headless());
            state.apply_window_startup_requests();
            let cwd = state.ws.cwd.clone();
            state.ws.windows.register(&cwd);
        }
        state
    }

    /// Every field at its default, nothing read from disk but the provider registry.
    fn blank(data_dir: PathBuf) -> Self {
        // A state saves several times in every test, and no test can tell what a power cut
        // would leave: the flush to the drive is skipped. Temporary file, rename and errors stay.
        #[cfg(any(test, feature = "test-support"))]
        lumen_common::fs_atomic::skip_flush_for_tests();
        // Read before the registry: an answer that arrives while it is built is looked at again.
        let login_env_seen = lumen_core::proc::login_env::generation();
        lumen_core::fsutil::claim_data_folder(&data_dir);
        let providers = Arc::new(ProviderRegistry::discover_in(&data_dir));
        let bots = bots_ui::BotsUi::new(&data_dir);
        let persist_path = data_dir.join(lumen_core::paths::SESSIONS_FILE);
        let log_path = data_dir.join(lumen_core::paths::SESSIONS_LOG_FILE);
        Self {
            #[cfg(any(test, feature = "test-support"))]
            jobs_end: crate::test_hooks::JobsEnd::default(),
            #[cfg(any(test, feature = "test-support"))]
            _test_dir: lumen_common::testutil::holding(&data_dir),
            chats: ChatList::new(),
            composer: Composer::new(),
            models: ModelChoice::new(providers, login_env_seen),
            chat: ChatRuntime::new(&data_dir),
            transcript: Transcript::new(),
            layout: Layout::new(),
            frame: FrameState::new(),
            palette: Palette::new(),
            code: CodeTools::new(),
            preview: Preview::new(),
            terms: Terminals::new(&data_dir),
            fleet: Fleet::new(&data_dir),
            ws: WorkspaceState::new(&data_dir),
            files: FileOps::new(&data_dir),
            ext: Extensions::new(&data_dir),
            automation: AutomationState::new(bots),
            attention: Attention::new(&data_dir),
            app: AppShell::new(&data_dir),
            host: Host::new(&data_dir),
            status: StatusMessage::ready(),
            store: PersistState::new(persist_path, log_path),
            scm: crate::ScmState::default(),
            forge: forge_pages::ForgeUi::default(),
            pages: pages::Pages::default(),
        }
    }

    /// First run (no stored sessions): one empty session, or the seeded data when asked for.
    fn seed_first_run(&mut self, seed_data: bool) {
        let sample_data = seed_data
            || lumen_common::proc::login_env::var("LUMEN_SEED_DATA")
                .is_ok_and(|value| sample_data_flag_enabled(Some(&value)));
        if sample_data {
            self.host.sample_data = true;
            self.models.provider = connections::FIXTURE_PROVIDER.into();
            self.models.model = connections::FIXTURE_MODEL.into();
        }
        let (sessions, tokens, cost) = if sample_data {
            seed_sample_data()
        } else {
            (
                vec![Session {
                    extra: Default::default(),
                    id: String::new(),
                    parent_id: None,
                    title: NEW_SESSION_TITLE.into(),
                    badge: "A".into(),
                    badge_color: 0,
                    messages: Vec::new(),
                    updated: now_secs(),
                    unread: false,
                }],
                0,
                0.0,
            )
        };
        self.chats.sessions = sessions;
        self.chats.total_tokens = tokens;
        self.chats.total_cost = cost;
        self.chats.reset_serial();
        self.ensure_session_ids();
        self.save();
    }

    /// Repair what a crash left behind and load the sidecars (draft, extensions, viewer).
    fn finish_startup(&mut self) {
        self.ensure_session_ids();
        self.accounts_ensure_loaded_at();
        lumen_i18n::set_current(self.lang());
        self.relocalize_status();
        if !self.host.headless {
            lumen_workspace::hook_gate::show_notices_here();
            self.load_crash_report();
        }
        // Replies an agent in the daemon is still writing are not interrupted ones.
        let held = self.plan_held_turns();
        let lost = self.mark_lost_turns(&held);
        if self.repair_interrupted_turns(&held.running) {
            self.save();
            self.resume_interrupted_active_turn();
        } else if lost {
            // Offered for retry, never sent again by itself: the agent may have acted already.
            self.save();
        }
        let stamp = self.store_stamp();
        self.mark_sessions_synced(stamp);
        if !self.host.headless {
            self.load_draft_sidecar();
            self.sync_open_tabs();
        }
        self.refresh_runtime_extensions();
        self.ensure_valid_model();
        settings::install_token_source(self.host.data_dir.clone());
        if !self.host.headless {
            self.refresh_model_catalog();
        }
        self.agent_status_startup();
        self.enforce_admin_policy();
        self.report_admin_policy();
        if !self.host.headless {
            if self.has_restore_seed() {
                self.files.tree.viewer_restore_path.clear();
                self.ws.restore_scroll = None;
                if let Some(path) = self.take_restore_next() {
                    self.reopen_file(&path);
                }
            } else if !self.files.tree.viewer_restore_path.is_empty() {
                let path = std::mem::take(&mut self.files.tree.viewer_restore_path);
                let scroll = self.ws.restore_scroll.take();
                self.reopen_file(&path);
                self.ws.restore_scroll = scroll;
            }
            self.refresh_files();
            self.refresh_notes();
        }
        if !self.host.headless {
            self.announce_pending_hooks();
            self.announce_pending_mcp();
        }
        for notice in self.host.take_notices() {
            self.push_system(notice);
        }
        self.join_held_turns(held);
        self.store.bench_seen = self.layout.bench.clone();
    }

    pub fn active_index(&self) -> usize {
        self.chats.active_index()
    }

    pub fn active_session(&self) -> Option<&Session> {
        self.chats.active_session()
    }

    pub(crate) fn active_session_mut(&mut self) -> Option<&mut Session> {
        self.chats.active_session_mut()
    }

    /// A session title as the interface shows it: the placeholder title of an empty session is
    /// stored in English and reads in the interface language.
    #[must_use]
    pub fn display_session_title(title: &str) -> String {
        if title == NEW_SESSION_TITLE {
            lumen_i18n::tr("shell.tabs.new_session")
        } else {
            title.to_owned()
        }
    }

    pub(crate) fn session_title(&self) -> &str {
        self.active_session()
            .map(|s| s.title.as_str())
            .unwrap_or(NEW_SESSION_TITLE)
    }

    pub fn selected_model(&self) -> Option<&ModelSpec> {
        self.models
            .providers
            .find(&self.models.provider, &self.models.model)
    }

    pub fn provider_label(&self) -> String {
        self.selected_model()
            .map(|m| m.provider_label.clone())
            .unwrap_or_else(|| self.models.provider.clone())
    }

    pub fn model_label(&self) -> String {
        if let Some(label) = self.remote_model_label() {
            return label;
        }
        self.selected_model()
            .map(|m| m.label.clone())
            .unwrap_or_else(|| self.models.model.clone())
    }

    pub fn cwd_display(&self) -> String {
        tilde_display(&self.ws.cwd, home_dir().as_deref())
    }

    /// Display a path with a leading home directory shortened to `~`.
    pub fn tilde_path(&self, path: &str) -> String {
        tilde_display(Path::new(path), home_dir().as_deref())
    }

    pub(crate) fn home(&mut self) {
        let left = self.draft_key();
        self.chats.active = 0;
        self.follow_draft(&left);
        self.palette.picker = PickerKind::None;
        self.transcript.jump_to_end();
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.save();
    }
}
