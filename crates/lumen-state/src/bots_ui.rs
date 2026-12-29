//! Bots in the app: the bot list, the Bots settings pane, the templates dialog and the live
//! connectors. The model, home folders, memory, connectors and routing live in `lumen-bots`;
//! this module holds the UI state and the `State::bots_*` actions the view calls.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lumen_bots::connector::ConnectorStatus;
use lumen_bots::items::{Item, ItemsBoard};
use lumen_bots::memory::{Fact, HistoryEntry, MemoryFiles};
use lumen_bots::model::{
    Bot, BotMode, BotSchedule, BotScope, ConnectorConfig, ConnectorKind, WebhookConfig,
    WebhookProvider,
};
use lumen_bots::rooms::{GroupRoom, RoomStore, apply_rooms};
use lumen_bots::secrets::{self, KeychainSecretStore, SecretStore};
use lumen_bots::templates::{self, Category, Template};
use lumen_bots::{AccessRequest, BotEvent, BotManager, BotStore, HostDeps, Hub, ProviderRunner};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::bots_host::{Restarts, ServiceLease, Stamp, keep_run_marks, request_restart, stamp};
use crate::settings::{Confirm, SettingsField, SettingsPane};

mod activity;
mod pages;
pub use activity::BotChatRow;
pub use pages::BotPage;

/// How often the connectors and schedules are looked at.
const POLL: Duration = Duration::from_millis(700);

/// Global bot preferences (`<data>/bots/prefs.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotPrefs {
    pub enabled: bool,
    pub cleanup_finished: bool,
    /// Time of the newest message the owner has seen, by bot id.
    pub seen: std::collections::BTreeMap<String, u64>,
}

impl Default for BotPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            cleanup_finished: true,
            seen: std::collections::BTreeMap::new(),
        }
    }
}

/// State of the templates dialog.
#[derive(Clone, Debug, Default)]
pub struct TemplatesUi {
    pub open: bool,
    pub category: Option<Category>,
    pub selected: Option<&'static str>,
    /// Scroll offset of the template list, in pixels.
    pub scroll: f32,
}

/// One row of the sidebar Bots section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotRow {
    pub id: String,
    pub name: String,
    pub running: bool,
    pub paused: bool,
    pub created_at: u64,
    /// Latest message of any of the bot's conversations; empty while it has none.
    pub preview: String,
    /// Time of that message; `0` while there is none.
    pub last_at: u64,
    /// An agent run is answering for this bot now.
    pub working: bool,
    /// The bot said something the owner has not opened.
    pub unread: bool,
    /// Nothing is running or listening for this bot.
    pub sleeping: bool,
    /// The home chat followed by the platform conversations.
    pub chats: Vec<BotChatRow>,
    /// Home chat session id (empty when none yet) and its title.
    pub home_session: String,
    pub home_title: String,
}

/// One agent a bot can use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentChoice {
    pub provider: String,
    pub model: String,
    pub label: String,
}

pub(crate) struct BotsUi {
    store: BotStore,
    secrets: Arc<KeychainSecretStore>,
    manager: BotManager,
    /// Declared after `manager`: hosts stop before the lock is released.
    lease: ServiceLease,
    data_dir: PathBuf,
    /// `bots.json`, `prefs.json`, `rooms.json` and `automations.json` as last read.
    disk: [Stamp; 4],
    restarts: Restarts,
    hub: Arc<Hub>,
    pub(crate) bots: Vec<Bot>,
    pub(crate) prefs: BotPrefs,
    pub(crate) selected: Option<String>,
    /// Card of the items board the Previous/Next item shortcuts stand on.
    pub(crate) selected_item: Option<String>,
    pub(crate) templates: TemplatesUi,
    /// New bot dialog open.
    pub(crate) new_open: bool,
    /// Selected blob avatar (0 = none yet) in the New bot dialog.
    new_avatar: usize,
    /// Import bot dialog open and selected source.
    import_open: bool,
    import_source: usize,
    /// Share bot dialog open and options.
    share_open: bool,
    share_active: bool,
    share_memory: bool,
    share_skills: bool,
    share_copied: bool,
    /// Sidebar Bots section collapsed and empty-state dismissed.
    collapsed: bool,
    empty_dismissed: bool,
    /// Conversation summaries behind the sidebar rows.
    activity: activity::ActivityCache,
    /// Pixel scroll of the sidebar bot list.
    sidebar_scroll: f32,
    /// Sidebar search open, and bot ids whose nested chats are expanded.
    search_open: bool,
    open_chats: Vec<String>,
    pub(crate) connector_open: Option<ConnectorKind>,
    /// The subpage of the open bot that is showing.
    pub(crate) page: BotPage,
    room_store: RoomStore,
    pub(crate) rooms: Vec<GroupRoom>,
    last_sweep: Option<Instant>,
    /// Set by the scene builders: show data-relative paths so renders are identical everywhere.
    scene: bool,
    last_poll: Option<Instant>,
    fingerprint: u64,
    /// Last seen `(events, access requests)` per bot for notification edge detection.
    notify_marks: std::collections::HashMap<String, (usize, usize)>,
    prefs_path: PathBuf,
    /// Last failed store write, reported on the next tick.
    save_error: Option<String>,
}

impl std::fmt::Debug for BotsUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BotsUi")
            .field("bots", &self.bots.len())
            .finish_non_exhaustive()
    }
}

#[cfg(not(any(test, feature = "test-support")))]
fn bot_secrets(data_dir: &std::path::Path, legacy: PathBuf) -> KeychainSecretStore {
    KeychainSecretStore::new(data_dir.to_path_buf(), legacy)
}

/// Tests must never read or write the developer's real credential store.
#[cfg(any(test, feature = "test-support"))]
fn bot_secrets(data_dir: &std::path::Path, legacy: PathBuf) -> KeychainSecretStore {
    let store = Arc::new(lumen_common::secrets::SecretStore::file_only(data_dir));
    KeychainSecretStore::with_store(data_dir.to_path_buf(), legacy, store)
}

/// Safe mode starts no connectors and no schedules.
const fn background_allowed(wanted: bool, safe_mode: bool) -> bool {
    wanted && !safe_mode
}

impl BotsUi {
    pub(crate) fn new(data_dir: &std::path::Path) -> Self {
        let root = data_dir.join("bots");
        let store = BotStore::new(root.clone());
        // Tokens live in the OS credential store; the older plaintext file moves in on first use.
        let secrets = Arc::new(bot_secrets(data_dir, root.join("secrets.json")));
        let hub = Arc::new(Hub::default());
        let deps = HostDeps {
            store: store.clone(),
            secrets: Arc::<KeychainSecretStore>::clone(&secrets),
            runner: Arc::new(ProviderRunner::discovering()),
            hub: Arc::clone(&hub),
            state_dir: Some(root.join("state")),
            poll_secs: 25,
            imessage_sender: None,
        };
        let prefs_path = root.join("prefs.json");
        // Stamped before the reads: a write in between is read again on the next tick.
        let disk = disk_stamps(data_dir);
        let prefs = read_prefs(&prefs_path).unwrap_or_default();
        let bots = store.load();
        let room_store = RoomStore::new(root.clone());
        let rooms = room_store.load();
        Self {
            store,
            secrets,
            manager: BotManager::new(deps),
            lease: ServiceLease::new(data_dir),
            data_dir: data_dir.to_path_buf(),
            disk,
            restarts: Restarts::default(),
            hub,
            bots,
            prefs,
            selected: None,
            selected_item: None,
            templates: TemplatesUi::default(),
            new_open: false,
            new_avatar: 0,
            import_open: false,
            import_source: 0,
            share_open: false,
            share_active: false,
            share_memory: true,
            share_skills: true,
            share_copied: false,
            collapsed: false,
            empty_dismissed: false,
            search_open: false,
            open_chats: Vec::new(),
            activity: activity::ActivityCache::default(),
            sidebar_scroll: 0.0,
            connector_open: None,
            page: BotPage::default(),
            room_store,
            rooms,
            last_sweep: None,
            scene: false,
            last_poll: None,
            fingerprint: 0,
            notify_marks: std::collections::HashMap::new(),
            prefs_path,
            save_error: None,
        }
    }

    /// Only the process holding the lease runs hosts: every call that starts one comes here.
    fn sync(&mut self) {
        let effective = apply_rooms(&self.bots, &self.rooms);
        self.manager
            .sync(&effective, self.prefs.enabled && self.lease.held());
    }

    /// Say whether this process may run connectors and schedules, and start them when it is
    /// the one that gets to.
    pub(crate) fn set_background(&mut self, wanted: bool) {
        let wanted = background_allowed(wanted, lumen_common::safe_mode::active());
        self.lease.set_wanted(wanted);
        if wanted {
            self.take_over();
        } else {
            self.sync();
        }
    }

    /// Become the running process when no other one is. True when that happened now.
    fn take_over(&mut self) -> bool {
        let waited = self.lease.elsewhere();
        if !self.lease.acquire() {
            return false;
        }
        // The last holder may have run schedules and saved since this process read them.
        self.disk = Default::default();
        self.refresh_from_disk();
        self.restarts.take(&self.data_dir);
        self.sync();
        waited
    }

    pub(crate) const fn runs_services(&self) -> bool {
        self.lease.held()
    }

    /// Read what other processes changed. True when `automations.json` changed.
    fn refresh_from_disk(&mut self) -> bool {
        if self.scene {
            return false;
        }
        let now = disk_stamps(&self.data_dir);
        let [list, prefs, rooms, automations] = std::array::from_fn(|i| now[i] != self.disk[i]);
        self.disk = now;
        if list {
            let mut next = self.store.load();
            keep_run_marks(&self.bots, &mut next);
            self.bots = next;
        }
        if prefs && let Some(saved) = read_prefs(&self.prefs_path) {
            self.prefs = saved;
        }
        if rooms {
            self.rooms = self.room_store.load();
        }
        let restart = if self.lease.held() {
            self.restarts.take(&self.data_dir)
        } else {
            Default::default()
        };
        for id in &restart {
            self.manager.restart(id);
        }
        if list || prefs || rooms || !restart.is_empty() {
            self.sync();
        }
        automations
    }

    /// Restart one bot's host after its tokens changed, here or in the process that runs it.
    fn restart_host(&mut self, bot_id: &str) {
        self.manager.restart(bot_id);
        if self.lease.elsewhere()
            && let Err(err) = request_restart(&self.data_dir, bot_id)
        {
            self.save_error = Some(crate::error_text::localize(&err.to_string()));
        }
    }

    /// The combined system prompt and folder of the bot whose home chat is `session_id`.
    pub(crate) fn chat_binding_for(&self, session_id: &str) -> Option<(PathBuf, String)> {
        let bot = self
            .bots
            .iter()
            .find(|bot| !bot.home_session.is_empty() && bot.home_session == session_id)?;
        let cwd = lumen_bots::runner::resolve_cwd(&self.store, bot).ok()?;
        let system = lumen_bots::runner::load_system(&self.store, bot, "Lumen chat");
        Some((cwd, system))
    }

    fn save_bots(&mut self) {
        if let Err(err) = self.store.save(&self.bots) {
            self.save_error = Some(crate::error_text::localize(&err.to_string()));
        }
    }

    fn save_prefs(&mut self) {
        if let Some(parent) = self.prefs_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.prefs)
            && let Err(err) = lumen_core::fsutil::write_private(&self.prefs_path, text)
        {
            self.save_error = Some(crate::error_text::localize(&err.to_string()));
        }
    }

    fn bot_mut(&mut self) -> Option<&mut Bot> {
        let id = self.selected.clone()?;
        self.bots.iter_mut().find(|bot| bot.id == id)
    }

    fn selected_bot(&self) -> Option<&Bot> {
        let id = self.selected.as_deref()?;
        self.bots.iter().find(|bot| bot.id == id)
    }

    /// Service due work that is not host I/O: PR watch polls, verified webhooks and the
    /// workspace cleanup sweep. Returns true when bots were saved.
    fn service_due(&mut self, now: u64) -> bool {
        let mut saved = false;
        for bot in &mut self.bots {
            if self.manager.poll_pr_watch(bot, now) {
                saved = true;
            }
        }
        for missed in self.hub.take_missed() {
            let Some(bot) = self.bots.iter().find(|bot| bot.id == missed.bot_id) else {
                continue;
            };
            let note = crate::i18n::tr_args(
                "surfaces.discord.missed",
                &[
                    ("count", crate::i18n::Arg::Usize(missed.count)),
                    ("channel", crate::i18n::Arg::Str(&missed.chat)),
                ],
            );
            let label = missed.connector.title();
            self.manager
                .note_home(bot, lumen_bots::EventKind::Limited, label, &note, now);
        }
        for claim in lumen_bots::webhooks::claim_inbox(self.store.root()) {
            let event = &claim.event;
            let Some(bot) = self
                .bots
                .iter()
                .find(|bot| bot.id == event.bot_id)
                .filter(|bot| {
                    bot.webhooks.iter().any(|hook| {
                        hook.id == event.hook_id && lumen_bots::webhooks::accepts(hook, event)
                    })
                })
                .cloned()
            else {
                // Nothing to run for it, now or later.
                claim.finish();
                continue;
            };
            let label = format!("{} {}", event.provider.title(), event.event);
            if claim.interrupted() {
                // It may have acted already: list it, keep it in the home chat, never rerun.
                let note = crate::i18n::tr_args(
                    "surfaces.webhook.interrupted",
                    &[("event", crate::i18n::Arg::Str(&label))],
                );
                self.manager
                    .webhook_interrupted(&bot, claim, &label, &note, now);
                continue;
            }
            self.hub
                .note(&bot.id, lumen_bots::EventKind::Webhook, label);
            self.manager.run_webhook(&bot, claim);
        }
        if self.prefs.enabled
            && self.prefs.cleanup_finished
            && self
                .last_sweep
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(600))
        {
            self.last_sweep = Some(Instant::now());
            let removed = self.manager.cleanup_workspaces(&self.bots, now);
            if !removed.is_empty() {
                saved = true;
            }
        }
        saved
    }
}

fn read_prefs(path: &std::path::Path) -> Option<BotPrefs> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn disk_stamps(data_dir: &std::path::Path) -> [Stamp; 4] {
    [
        stamp(&data_dir.join("bots").join(lumen_bots::store::LIST_FILE)),
        stamp(&data_dir.join("bots/prefs.json")),
        stamp(&data_dir.join("bots").join(lumen_bots::rooms::ROOMS_FILE)),
        stamp(&data_dir.join("automations.json")),
    ]
}

/// The look prompt used when the owner leaves it empty.
fn default_look_prompt() -> String {
    "Look around the workspace and home folder. Note what changed since yesterday, what is stale or blocked, and what needs attention.".to_owned()
}

fn split_list(text: &str) -> Vec<String> {
    text.split([',', '\n', ' '])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

impl State {
    // ---- reading -------------------------------------------------------------------------

    /// Whether this process has a live host for `bot_id`.
    #[cfg(test)]
    pub(crate) fn bots_host_running(&self, bot_id: &str) -> bool {
        self.automation.bots.manager.is_running(bot_id)
    }

    /// Another Lumen process on this data directory runs the bot connectors and schedules.
    pub fn bots_hosted_elsewhere(&self) -> bool {
        self.automation.bots.lease.elsewhere()
    }

    /// Whether bots are turned on.
    pub fn bots_enabled(&self) -> bool {
        self.automation.bots.prefs.enabled
    }

    /// The global bot preferences.
    pub fn bots_prefs(&self) -> &BotPrefs {
        &self.automation.bots.prefs
    }

    /// Every bot, in creation order.
    pub fn bots_list(&self) -> &[Bot] {
        &self.automation.bots.bots
    }

    /// The bot whose page is open.
    pub fn bots_selected(&self) -> Option<&Bot> {
        self.automation.bots.selected_bot()
    }

    /// Rows for the sidebar Bots section (empty when bots are off or none exist).
    pub fn bots_sidebar_rows(&self) -> Vec<BotRow> {
        if !self.automation.bots.prefs.enabled {
            return Vec::new();
        }
        self.automation
            .bots
            .bots
            .iter()
            .map(|bot| {
                let activity = self.bot_activity(bot);
                let running = self.automation.bots.manager.is_running(&bot.id)
                    || (self.automation.bots.lease.elsewhere()
                        && self.automation.bots.prefs.enabled
                        && !bot.paused
                        && bot.connectors.iter().any(|c| c.enabled));
                BotRow {
                    preview: activity.preview,
                    last_at: activity.last_at,
                    working: activity.working,
                    unread: activity.unread,
                    sleeping: !activity.working && (bot.paused || !running),
                    chats: activity.chats,
                    id: bot.id.clone(),
                    name: bot.name.clone(),
                    running,
                    paused: bot.paused,
                    created_at: bot.created_at,
                    home_session: bot.home_session.clone(),
                    home_title: if bot.home_session.is_empty() {
                        String::new()
                    } else {
                        self.chats
                            .sessions
                            .iter()
                            .find(|s| s.id == bot.home_session)
                            .map_or_else(|| format!("{} chat", bot.name), |s| s.title.clone())
                    },
                }
            })
            .collect()
    }

    /// The bot's home folder.
    pub fn bots_home_dir(&self, bot: &Bot) -> PathBuf {
        self.automation.bots.store.home_dir(bot)
    }

    /// The home folder as shown on the page: the full path, or a data-relative one in scenes.
    pub fn bots_home_label(&self, bot: &Bot) -> String {
        if self.automation.bots.scene {
            format!("bots/{}", bot.folder)
        } else {
            self.automation
                .bots
                .store
                .home_dir(bot)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// Live status of each enabled connector of `bot_id`.
    pub fn bots_connector_status(&self, bot_id: &str, kind: ConnectorKind) -> ConnectorStatus {
        self.automation
            .bots
            .manager
            .statuses(bot_id)
            .into_iter()
            .find(|(k, _)| *k == kind)
            .map_or(ConnectorStatus::Stopped, |(_, status)| status)
    }

    /// Whether a token is saved for one secret field of a connector.
    pub fn bots_has_secret(&self, bot_id: &str, kind: ConnectorKind, field: &str) -> bool {
        self.automation.bots.secrets.has(
            secrets::SERVICE,
            &secrets::account(bot_id, kind.slug(), field),
        )
    }

    /// People who asked a bot without being allowed.
    pub fn bots_access_requests(&self, bot_id: &str) -> Vec<AccessRequest> {
        self.automation.bots.hub.access_requests(bot_id)
    }

    /// Recent activity of one bot, newest first.
    pub fn bots_events(&self, bot_id: &str) -> Vec<BotEvent> {
        let mut events = self.automation.bots.hub.events(Some(bot_id));
        events.reverse();
        events.truncate(12);
        events
    }

    /// Agents a bot can run on (index 0 is "follow the app default").
    pub fn bots_agent_choices(&self) -> Vec<AgentChoice> {
        self.models
            .providers
            .models()
            .iter()
            .filter(|spec| spec.available)
            .map(|spec| AgentChoice {
                provider: spec.provider.clone(),
                model: spec.id.clone(),
                label: format!("{} / {}", spec.provider_label, spec.label),
            })
            .collect()
    }

    /// The memory facts of the open bot.
    pub fn bots_memory_facts(&self) -> Vec<Fact> {
        self.automation
            .bots
            .selected_bot()
            .and_then(|bot| {
                MemoryFiles::new(&self.automation.bots.store.home_dir(bot))
                    .load()
                    .ok()
            })
            .map(|memory| memory.facts().to_vec())
            .unwrap_or_default()
    }

    /// The memory history of the open bot, newest first.
    pub fn bots_memory_history(&self) -> Vec<HistoryEntry> {
        let mut history = self
            .automation
            .bots
            .selected_bot()
            .map(|bot| MemoryFiles::new(&self.automation.bots.store.home_dir(bot)).history())
            .unwrap_or_default();
        history.reverse();
        history.truncate(8);
        history
    }

    /// Lines, words and a one-line description of the open bot's soul, and whether it is still
    /// the starter text.
    pub fn bots_soul_summary(&self) -> Option<(usize, usize, String, bool)> {
        let bot = self.automation.bots.selected_bot()?;
        let text = lumen_bots::home::read_text(
            &self
                .automation
                .bots
                .store
                .home_dir(bot)
                .join(lumen_bots::home::SOUL_FILE),
        )
        .ok()?;
        Some((
            text.lines().count(),
            text.split_whitespace().count(),
            lumen_bots::home::soul_description(&text),
            lumen_bots::home::is_starter_soul(&text),
        ))
    }

    /// Templates matching the dialog's search and category.
    pub fn bots_template_matches(&self) -> Vec<&'static Template> {
        let query = self.app.settings_ui.text(SettingsField::BotTemplateSearch);
        templates::filter(query, self.automation.bots.templates.category)
    }

    /// The dialog state.
    pub fn bots_templates(&self) -> &TemplatesUi {
        &self.automation.bots.templates
    }

    /// Whether the New bot dialog is open.
    #[must_use]
    pub const fn bots_new_open(&self) -> bool {
        self.automation.bots.new_open
    }

    /// Blob avatar number picked in the New bot dialog (0 = none).
    #[must_use]
    pub const fn bots_new_avatar(&self) -> usize {
        self.automation.bots.new_avatar
    }

    /// Cycle the New bot dialog's preview avatar.
    pub fn bots_cycle_new_avatar(&mut self) {
        self.automation.bots.new_avatar = (self.automation.bots.new_avatar % 6) + 1;
    }

    /// Whether the Import bot dialog is open.
    #[must_use]
    pub const fn bots_import_open(&self) -> bool {
        self.automation.bots.import_open
    }

    /// Selected import source index and label.
    #[must_use]
    pub const fn bots_import_source(&self) -> usize {
        self.automation.bots.import_source
    }

    /// Import source labels (brand names are not translated).
    pub const BOT_IMPORT_SOURCES: [&'static str; 4] =
        ["Claude Code", "Codex", "OpenClaw", "Lumen export"];

    /// Open the Import bot dialog.
    pub fn bots_open_import(&mut self) {
        self.automation.bots.import_open = true;
        self.automation.bots.import_source = 0;
        self.settings_set_text(SettingsField::BotImportName, "");
        self.settings_set_text(SettingsField::BotImportExport, "");
        self.settings_focus_field(SettingsField::BotImportName);
    }

    /// Close the Import bot dialog.
    pub fn bots_close_import(&mut self) {
        self.automation.bots.import_open = false;
        self.settings_blur();
    }

    /// Cycle the Import bot dialog source.
    pub fn bots_cycle_import_source(&mut self) {
        self.automation.bots.import_source =
            (self.automation.bots.import_source + 1) % Self::BOT_IMPORT_SOURCES.len();
    }

    /// Import a bot from an exported folder/file, or report that none was found.
    pub fn bots_import_draft(&mut self) -> Option<String> {
        let name = self
            .app
            .settings_ui
            .text(SettingsField::BotImportName)
            .trim()
            .to_owned();
        let source = self.automation.bots.import_source;
        let path = self
            .app
            .settings_ui
            .text(SettingsField::BotImportExport)
            .trim()
            .to_owned();
        let imported = if path.is_empty() {
            None
        } else {
            let p = std::path::Path::new(&path);
            let file = if p.is_dir() {
                [
                    p.join("SOUL.md"),
                    p.join("bot.json"),
                    p.join("instructions.md"),
                ]
                .into_iter()
                .find(|candidate| candidate.is_file())
            } else if p.is_file() {
                Some(p.to_path_buf())
            } else {
                None
            };
            file.and_then(|file| std::fs::read_to_string(file).ok())
        };
        let Some(text) = imported else {
            self.settings_note(crate::i18n::tr(
                "korean.msg.no_bots_found_to_import_choose_a_source",
            ));
            return None;
        };
        let now = lumen_core::timeutil::now_secs();
        let mut list = std::mem::take(&mut self.automation.bots.bots);
        let korean = self.lang() == crate::Language::Ko;
        let created = self
            .automation
            .bots
            .store
            .create_in(&mut list, &name, None, now, korean);
        match created {
            Ok(mut bot) => {
                let trimmed = text.trim();
                bot.instructions = if trimmed.is_empty() {
                    crate::i18n::tr_with(
                        "korean.msg.imported_from",
                        &[("a1", &(Self::BOT_IMPORT_SOURCES[source])), ("path", &path)],
                    )
                } else {
                    trimmed.chars().take(8_000).collect()
                };
                if let Some(stored) = list.iter_mut().find(|b| b.id == bot.id) {
                    stored.instructions = bot.instructions.clone();
                }
                if let Err(err) = self.automation.bots.store.save(&list) {
                    self.automation.bots.bots = list;
                    self.settings_note(crate::i18n::tr_with(
                        "korean.msg.cannot_save_the_bot",
                        &[("err", &err)],
                    ));
                    return None;
                }
                self.automation.bots.bots = list;
                self.automation.bots.import_open = false;
                self.automation.bots.sync();
                self.bots_open(Some(&bot.id));
                Some(bot.id)
            }
            Err(err) => {
                self.automation.bots.bots = list;
                self.settings_note(crate::i18n::tr_with(
                    "korean.msg.cannot_create_the_bot",
                    &[("err", &err)],
                ));
                None
            }
        }
    }

    /// Whether the sidebar Bots section is collapsed.
    #[must_use]
    pub const fn bots_collapsed(&self) -> bool {
        self.automation.bots.collapsed
    }

    /// Collapse or expand the sidebar Bots section.
    pub fn bots_toggle_collapsed(&mut self) {
        self.automation.bots.sidebar_scroll = 0.0;
        self.automation.bots.collapsed = !self.automation.bots.collapsed;
    }

    /// Whether the sidebar Bots empty-state card was dismissed.
    #[must_use]
    pub const fn bots_empty_dismissed(&self) -> bool {
        self.automation.bots.empty_dismissed
    }

    /// Hide the sidebar Bots empty-state card.
    pub fn bots_dismiss_empty(&mut self) {
        self.automation.bots.empty_dismissed = true;
    }

    /// Whether the sidebar Bots search field is open.
    #[must_use]
    pub const fn bots_sidebar_search_open(&self) -> bool {
        self.automation.bots.search_open
    }

    /// Open or close the sidebar Bots search field.
    pub fn bots_toggle_sidebar_search(&mut self) {
        self.automation.bots.search_open = !self.automation.bots.search_open;
        if self.automation.bots.search_open {
            self.settings_set_text(SettingsField::BotSidebarSearch, "");
            self.settings_focus_field(SettingsField::BotSidebarSearch);
        } else {
            self.settings_set_text(SettingsField::BotSidebarSearch, "");
        }
    }

    /// Whether the bot's nested chats are expanded.
    #[must_use]
    pub fn bots_chats_open(&self, id: &str) -> bool {
        self.automation
            .bots
            .open_chats
            .iter()
            .any(|open| open == id)
    }

    /// Expand or collapse a bot's nested chats.
    pub fn bots_toggle_chats(&mut self, id: &str) {
        if let Some(pos) = self
            .automation
            .bots
            .open_chats
            .iter()
            .position(|open| open == id)
        {
            self.automation.bots.open_chats.remove(pos);
        } else {
            self.automation.bots.open_chats.push(id.to_owned());
        }
    }

    /// Pixel offset of the sidebar bot list.
    #[must_use]
    pub const fn bots_sidebar_scroll(&self) -> f32 {
        self.automation.bots.sidebar_scroll
    }

    /// Wheel over the sidebar bot list.
    pub(crate) fn bots_scroll_sidebar(&mut self, delta: f32) {
        let (content, view) = self.bots_list_geometry(self.sidebar_height());
        self.automation.bots.sidebar_scroll =
            (self.automation.bots.sidebar_scroll - delta).clamp(0.0, (content - view).max(0.0));
    }

    /// The rows the sidebar lists: all of them, or those matching its search field.
    #[must_use]
    pub fn bots_sidebar_visible_rows(&self) -> Vec<BotRow> {
        let mut rows = self.bots_sidebar_rows();
        if self.bots_sidebar_search_open() && !self.bots_collapsed() {
            let query = self
                .app
                .settings_ui
                .text(SettingsField::BotSidebarSearch)
                .trim()
                .to_lowercase();
            rows.retain(|bot| {
                query.is_empty()
                    || bot.name.to_lowercase().contains(&query)
                    || bot.home_title.to_lowercase().contains(&query)
            });
        }
        rows
    }

    /// Select a chat session by id (used by the sidebar chats tree).
    pub fn bots_select_chat(&mut self, session_id: &str) {
        if let Some(index) = self.chats.sessions.iter().position(|s| s.id == session_id) {
            self.select_session(index);
            self.home();
        }
    }

    /// Whether the Share bot dialog is open.
    #[must_use]
    pub const fn bots_share_open(&self) -> bool {
        self.automation.bots.share_open
    }

    /// Whether the selected bot is currently shared.
    #[must_use]
    pub const fn bots_share_active(&self) -> bool {
        self.automation.bots.share_active
    }

    /// Whether memory is included in the share.
    #[must_use]
    pub const fn bots_share_memory(&self) -> bool {
        self.automation.bots.share_memory
    }

    /// Whether skills are included in the share.
    #[must_use]
    pub const fn bots_share_skills(&self) -> bool {
        self.automation.bots.share_skills
    }

    /// Whether the last action copied the link.
    #[must_use]
    pub const fn bots_share_copied(&self) -> bool {
        self.automation.bots.share_copied
    }

    /// Share link for the selected bot.
    #[must_use]
    pub fn bots_share_link(&self) -> String {
        let id = self.automation.bots.selected.clone().unwrap_or_default();
        format!("https://lumen.app/shared/bots/{id}")
    }

    /// Open the Share bot dialog for the selected bot.
    pub fn bots_open_share(&mut self) {
        if self.automation.bots.selected.is_none() {
            return;
        }
        self.automation.bots.share_open = true;
        self.automation.bots.share_copied = false;
    }

    /// Close the Share bot dialog.
    pub fn bots_close_share(&mut self) {
        self.automation.bots.share_open = false;
        self.automation.bots.share_copied = false;
    }

    /// Toggle whether memory is included in the share.
    pub fn bots_toggle_share_memory(&mut self) {
        self.automation.bots.share_memory = !self.automation.bots.share_memory;
    }

    /// Toggle whether skills are included in the share.
    pub fn bots_toggle_share_skills(&mut self) {
        self.automation.bots.share_skills = !self.automation.bots.share_skills;
    }

    /// Publish the selected bot share.
    pub fn bots_share_now(&mut self) {
        self.automation.bots.share_active = true;
        self.automation.bots.share_copied = false;
        self.settings_note(crate::i18n::tr("korean.msg.bot_sharing_is_on"));
    }

    /// Stop sharing the selected bot.
    pub fn bots_stop_share(&mut self) {
        self.automation.bots.share_active = false;
        self.automation.bots.share_copied = false;
        self.settings_note(crate::i18n::tr("korean.msg.sharing_stopped"));
    }

    /// Copy the selected bot share link to the clipboard.
    pub fn bots_copy_share_link(&mut self) {
        let link = self.bots_share_link();
        let copied = self.clipboard_set(&link);
        self.automation.bots.share_copied = copied;
        if copied {
            self.settings_note(crate::i18n::tr("korean.msg.share_link_copied"));
        } else {
            self.settings_note(crate::i18n::tr("korean.msg.could_not_copy_the_link"));
        }
    }

    pub(crate) fn bots_share_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        if !self.automation.bots.share_open {
            return false;
        }
        if matches!(key, lumen_input::KeyInput::Escape) {
            self.bots_close_share();
            return true;
        }
        false
    }

    pub(crate) fn bots_import_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        if !self.automation.bots.import_open {
            return false;
        }
        if matches!(key, lumen_input::KeyInput::Escape) {
            self.bots_close_import();
            return true;
        }
        false
    }

    // ---- global preferences ---------------------------------------------------------------

    pub fn bots_set_enabled(&mut self, on: bool) {
        self.automation.bots.prefs.enabled = on;
        self.automation.bots.save_prefs();
        self.automation.bots.sync();
    }

    pub fn bots_set_cleanup_finished(&mut self, on: bool) {
        self.automation.bots.prefs.cleanup_finished = on;
        self.automation.bots.save_prefs();
    }

    // ---- creating, opening, removing -----------------------------------------------------

    /// Open the Bots pane on one bot's page (`None` = the list).
    pub fn bots_open(&mut self, id: Option<&str>) {
        if let Some(id) = id {
            self.bots_mark_seen(id);
        }
        self.note_feature("bots");
        self.automation.bots.selected = id
            .filter(|id| self.automation.bots.bots.iter().any(|bot| bot.id == *id))
            .map(str::to_owned);
        self.automation.bots.connector_open = None;
        self.automation.bots.page = BotPage::default();
        self.automation.bots.selected_item = None;
        self.show_settings_pane(SettingsPane::Bots);
        self.bots_load_fields();
    }

    /// Fill the page's text fields from the open bot.
    fn bots_load_fields(&mut self) {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return;
        };
        self.settings_set_text(SettingsField::BotName, &bot.name);
        self.settings_set_text(SettingsField::BotInstructions, &bot.instructions);
        let path = match &bot.scope {
            BotScope::Home => String::new(),
            BotScope::Project { path } => path.clone(),
            BotScope::Worktree { repo, .. } => repo.clone(),
        };
        self.settings_set_text(SettingsField::BotScopePath, &path);
        self.settings_set_text(SettingsField::BotTools, &bot.tools.join(", "));
        self.settings_set_text(SettingsField::BotMcpServers, &bot.mcp_servers.join(", "));
        self.settings_set_text(SettingsField::BotLookSchedule, &bot.look_around.schedule);
        self.settings_set_text(SettingsField::BotLookPrompt, &bot.look_around.prompt);
        self.settings_set_text(SettingsField::BotPrRepos, &bot.pr_watch.repos.join(", "));
    }

    /// Create a bot (`template_id` empty = blank), open its page and return its id.
    pub fn bots_create(&mut self, template_id: &str) -> Option<String> {
        let template = templates::find(template_id);
        let now = lumen_core::timeutil::now_secs();
        let mut list = std::mem::take(&mut self.automation.bots.bots);
        let korean = self.lang() == crate::Language::Ko;
        let created = self
            .automation
            .bots
            .store
            .create_in(&mut list, "", template, now, korean);
        self.automation.bots.bots = list;
        match created {
            Ok(bot) => {
                self.automation.bots.templates.open = false;
                self.automation.bots.sync();
                self.bots_open(Some(&bot.id));
                Some(bot.id)
            }
            Err(err) => {
                self.settings_note(crate::i18n::tr_with(
                    "korean.msg.cannot_create_the_bot",
                    &[("err", &err)],
                ));
                None
            }
        }
    }

    /// Delete the open bot (two presses) and its home folder.
    pub fn bots_delete_selected(&mut self) {
        let Some(id) = self.automation.bots.selected.clone() else {
            return;
        };
        if !self.settings_confirm(Confirm::BotRemove(id.clone())) {
            return;
        }
        let mut list = std::mem::take(&mut self.automation.bots.bots);
        let result = self.automation.bots.store.remove(&mut list, &id, true);
        self.automation.bots.bots = list;
        if let Err(err) = result {
            self.settings_note(crate::i18n::tr_with(
                "korean.msg.cannot_delete_the_bot",
                &[("err", &err)],
            ));
        }
        self.automation.bots.selected = None;
        self.automation.bots.sync();
    }

    // ---- the open bot ----------------------------------------------------------------------

    fn bots_edit(&mut self, change: impl FnOnce(&mut Bot)) {
        if let Some(bot) = self.automation.bots.bot_mut() {
            change(bot);
            self.automation.bots.save_bots();
            self.automation.bots.sync();
        }
    }

    pub fn bots_set_paused(&mut self, paused: bool) {
        self.bots_edit(|bot| bot.paused = paused);
    }

    pub fn bots_set_notifications_muted(&mut self, muted: bool) {
        self.bots_edit(|bot| bot.notifications = !muted);
    }

    pub fn bots_set_notify_needs_permission(&mut self, on: bool) {
        self.bots_edit(|bot| bot.notify_needs_permission = on);
    }

    pub fn bots_set_notify_task_complete(&mut self, on: bool) {
        self.bots_edit(|bot| bot.notify_task_complete = on);
    }

    pub fn bots_set_notify_could_not_finish(&mut self, on: bool) {
        self.bots_edit(|bot| bot.notify_could_not_finish = on);
    }

    /// Save the name field; an empty or duplicate name is made unique.
    pub fn bots_commit_name(&mut self) {
        let typed = self.app.settings_ui.text(SettingsField::BotName).to_owned();
        let clean = lumen_bots::model::clean_name(&typed);
        if clean.is_empty() {
            return;
        }
        let taken: Vec<String> = self
            .automation
            .bots
            .bots
            .iter()
            .filter(|b| Some(&b.id) != self.automation.bots.selected.as_ref())
            .map(|b| b.name.clone())
            .collect();
        let name = lumen_bots::model::free_name(&clean, &taken);
        self.bots_edit(|bot| bot.name = name);
    }

    pub fn bots_commit_instructions(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(SettingsField::BotInstructions)
            .trim()
            .to_owned();
        self.bots_edit(|bot| bot.instructions = text);
    }

    /// Pick the agent by index into [`State::bots_agent_choices`]; `None` follows the default.
    pub fn bots_set_agent(&mut self, index: Option<usize>) {
        let choice = index.and_then(|i| self.bots_agent_choices().into_iter().nth(i));
        self.bots_edit(|bot| {
            let (provider, model) = choice.map_or_else(Default::default, |c| (c.provider, c.model));
            bot.agent.provider = provider;
            bot.agent.model = model;
        });
    }

    /// Slot 0 follows the app default; slot n picks choice n - 1 of [`State::bots_agent_choices`].
    pub fn bots_pick_agent(&mut self, slot: usize) {
        self.bots_set_agent(slot.checked_sub(1));
    }

    /// Which connector's setup form is open.
    pub fn bots_connector_open(&self) -> Option<ConnectorKind> {
        self.automation.bots.connector_open
    }

    pub fn bots_set_mode(&mut self, mode: BotMode) {
        self.bots_edit(|bot| bot.agent.mode = mode);
    }

    /// Scope: 0 = home folder, 1 = a project folder, 2 = a git worktree of a repository.
    pub fn bots_set_scope(&mut self, kind: u8) {
        let path = self
            .app
            .settings_ui
            .text(SettingsField::BotScopePath)
            .trim()
            .to_owned();
        self.bots_edit(|bot| {
            bot.scope = match kind {
                1 => BotScope::Project { path },
                2 => BotScope::Worktree {
                    repo: path,
                    base: String::new(),
                },
                _ => BotScope::Home,
            };
        });
    }

    /// Store an uploaded avatar image (PNG/JPEG/GIF/WebP, up to 2 MB) for the selected bot from
    /// the file at `path` and save its record. Returns false and notes the reason on failure.
    pub fn bots_set_avatar_from_path(&mut self, path: &str) -> bool {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return false;
        };
        let bytes = match std::fs::read(path.trim()) {
            Ok(bytes) => bytes,
            Err(err) => {
                self.settings_note(crate::i18n::tr_with(
                    "korean.msg.could_not_read_the_avatar",
                    &[("err", &err)],
                ));
                return false;
            }
        };
        let dir = self.automation.bots.store.home_dir(&bot);
        match lumen_bots::home::save_avatar(&dir, &bytes) {
            Ok(name) => {
                self.bots_edit(|bot| bot.avatar = name);
                true
            }
            Err(err) => {
                self.settings_note(crate::i18n::tr_with(
                    "korean.msg.avatar_not_saved",
                    &[("err", &err)],
                ));
                false
            }
        }
    }

    /// Pick one of the bundled blob characters (1..=50) as the selected bot's picture.
    pub fn bots_set_blob_avatar(&mut self, number: usize) -> bool {
        if !(1..=50).contains(&number) {
            return false;
        }
        if self.automation.bots.selected_bot().is_none() {
            return false;
        }
        self.bots_edit(|bot| bot.avatar = format!("blob:{number:02}"));
        true
    }

    /// Remove the uploaded avatar and return to the letter tile.
    pub fn bots_clear_avatar(&mut self) -> bool {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return false;
        };
        for ext in ["png", "jpg", "jpeg", "gif", "webp"] {
            let _ = std::fs::remove_file(
                self.automation
                    .bots
                    .store
                    .home_dir(&bot)
                    .join(format!("avatar.{ext}")),
            );
        }
        self.bots_edit(|bot| bot.avatar.clear());
        true
    }

    /// Hand a workspace folder to `bot_id`: point the bot's work at it and start a takeover turn
    /// with the owner's goal (or the question when no goal was given).
    pub fn bots_take_over_workspace(
        &mut self,
        bot_id: &str,
        workspace_name: &str,
        path: &str,
        goal: &str,
    ) -> bool {
        let path = path.trim();
        if path.is_empty() || !std::path::Path::new(path).is_dir() {
            self.settings_note(crate::i18n::tr(
                "korean.meta.choose_an_existing_workspace_folder_to_h",
            ));
            return false;
        }
        if !self.automation.bots.bots.iter().any(|bot| bot.id == bot_id) {
            return false;
        }
        self.bots_edit(|bot| {
            bot.scope = BotScope::Project {
                path: path.to_owned(),
            };
        });
        let Some(updated) = self
            .automation
            .bots
            .bots
            .iter()
            .find(|bot| bot.id == bot_id)
            .cloned()
        else {
            return false;
        };
        let prompt = lumen_bots::handover::kickoff_prompt(&lumen_bots::handover::TakeOver {
            workspace: workspace_name.trim().to_owned(),
            path: path.to_owned(),
            agents: Vec::new(),
            goal: goal.trim().to_owned(),
        });
        self.automation
            .bots
            .manager
            .run_now(&updated, "handover", "Hand over", &prompt);
        self.automation.bots.hub.note(
            &updated.id,
            lumen_bots::EventKind::Command,
            crate::i18n::tr_with(
                "korean.msg.workspace_handed_over",
                &[("workspace_name", &workspace_name)],
            ),
        );
        true
    }

    /// Save the avatar path typed into the bot page.
    pub fn bots_apply_avatar_field(&mut self) {
        let path = self
            .app
            .settings_ui
            .text(SettingsField::BotAvatarPath)
            .trim()
            .to_owned();
        if path.is_empty() {
            return;
        }
        if self.bots_set_avatar_from_path(&path) {
            self.settings_set_text(SettingsField::BotAvatarPath, "");
        }
    }

    /// The Telegram pairing code of the selected bot (`pair NNNNNN`).
    pub fn bots_telegram_claim_code(&self) -> Option<String> {
        let bot = self.automation.bots.selected_bot()?;
        if self.automation.bots.scene {
            // Scenes show a fixed code: the real one is random per issue.
            return Some("pair 123456".to_owned());
        }
        Some(self.automation.bots.hub.telegram_claim_code(&bot.id))
    }

    /// Create a Slack app from the generated manifest using the configuration token in the
    /// connector form (or the saved one). The app id and install URL are reported in the note.
    pub fn bots_create_slack_app(&mut self) -> bool {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return false;
        };
        let bot_id = bot.id.clone();
        let mut token = self
            .app
            .settings_ui
            .text(SettingsField::BotTokenC)
            .trim()
            .to_owned();
        if token.is_empty() {
            token = self
                .automation
                .bots
                .secrets
                .get(
                    secrets::SERVICE,
                    &secrets::account(&bot_id, ConnectorKind::Slack.slug(), "config_token"),
                )
                .ok()
                .flatten()
                .unwrap_or_default();
        }
        if token.is_empty() {
            self.settings_note(crate::i18n::tr(
                "korean.msg.paste_the_slack_configuration_token_xoxe",
            ));
            return false;
        }
        let endpoint = bot
            .connector(ConnectorKind::Slack)
            .map(|config| config.endpoint.clone())
            .unwrap_or_default();
        let manifest = lumen_bots::slack_setup::manifest_for(
            &bot.name,
            &format!("{} - an AI teammate", bot.name),
        );
        self.spawn_task(
            "Slack app",
            move || lumen_bots::slack_setup::create_app(&endpoint, &token, &manifest, true),
            move |state, result| match result {
                Ok(app) => {
                    if let Some(app_token) = &app.app_token {
                        let _ = state.automation.bots.secrets.put(
                            secrets::SERVICE,
                            &secrets::account(&bot_id, ConnectorKind::Slack.slug(), "app_token"),
                            app_token,
                        );
                    }
                    state.settings_note(crate::i18n::tr_with(
                        "korean.msg.created_slack_app_open_to_install_it_the",
                        &[("a1", &app.app_id), ("a2", &app.authorize_url)],
                    ));
                }
                Err(err) => state.settings_note(crate::i18n::tr_with(
                    "korean.msg.slack_app_not_created",
                    &[("err", &err)],
                )),
            },
        );
        true
    }

    /// Path of the stored avatar image of `bot_id`, if any.
    pub fn bots_avatar_path(&self, bot_id: &str) -> Option<PathBuf> {
        let bot = self
            .automation
            .bots
            .bots
            .iter()
            .find(|bot| bot.id == bot_id)?;
        lumen_bots::home::avatar_path(&self.automation.bots.store.home_dir(bot), &bot.avatar)
    }

    /// Open the soul or memory file in the editor.
    pub fn bots_open_file(&mut self, file: &str) {
        let Some(bot) = self.automation.bots.selected_bot() else {
            return;
        };
        let path = self.automation.bots.store.home_dir(bot).join(file);
        self.open_file(&path.to_string_lossy());
    }

    // ---- memory ----------------------------------------------------------------------------

    fn bots_memory_op<T>(
        &mut self,
        op: impl FnOnce(&MemoryFiles<'_>, u64) -> Result<T, lumen_bots::home::HomeError>,
    ) -> Option<T> {
        let bot = self.automation.bots.selected_bot()?;
        let dir = self.automation.bots.store.home_dir(bot);
        let files = MemoryFiles::new(&dir);
        op(&files, lumen_core::timeutil::now_secs()).ok()
    }

    pub fn bots_memory_add(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(SettingsField::BotMemoryAdd)
            .to_owned();
        if let Some(Err(refusal)) = self.bots_memory_op(|files, now| files.add(&text, "you", now)) {
            self.settings_note(crate::i18n::tr_with(
                "korean.msg.not_saved",
                &[("refusal", &refusal)],
            ));
        } else {
            self.settings_set_text(SettingsField::BotMemoryAdd, "");
        }
    }

    pub fn bots_memory_forget(&mut self, anchor: &str) {
        let _ = self.bots_memory_op(|files, now| files.forget(anchor, "you", now));
    }

    pub fn bots_memory_undo(&mut self, entry: &HistoryEntry) {
        let _ = self.bots_memory_op(|files, now| files.undo(entry, now));
    }

    pub fn bots_memory_tidy(&mut self) {
        if let Some(removed) = self.bots_memory_op(|files, now| files.tidy(now)) {
            self.settings_note(crate::i18n::tr_with(
                "korean.msg.removed_duplicate_facts",
                &[("removed", &removed)],
            ));
        }
    }

    /// Tidy the memory with the bot's model on a background thread (one undoable snapshot).
    pub fn bots_memory_tidy_model(&mut self) {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return;
        };
        self.automation
            .bots
            .manager
            .spawn_tidy_memory(&bot, lumen_core::timeutil::now_secs());
        self.settings_note(crate::i18n::tr("bots.tidying_memory_with_the_model"));
    }

    // ---- items -----------------------------------------------------------------------------

    /// The open bot's items board, oldest first.
    pub fn bots_items(&self) -> Vec<Item> {
        self.automation
            .bots
            .selected_bot()
            .map(|bot| ItemsBoard::new(&self.automation.bots.store.home_dir(bot)).load())
            .unwrap_or_default()
    }

    /// The card the item shortcuts stand on, if it is still on the board.
    pub fn bots_selected_item(&self) -> Option<String> {
        let id = self.automation.bots.selected_item.as_ref()?;
        self.bots_items()
            .iter()
            .any(|item| item.id == *id)
            .then(|| id.clone())
    }

    /// Select the previous (`-1`) or next (`1`) card of the open bot's board; the first press
    /// takes the first (next) or last (previous) card.
    pub fn bots_step_item(&mut self, delta: i32) {
        let items = self.bots_items();
        if items.is_empty() {
            return;
        }
        let at = self
            .bots_selected_item()
            .and_then(|id| items.iter().position(|item| item.id == id));
        let len = i32::try_from(items.len()).unwrap_or(1);
        let next = match at {
            Some(at) => (i32::try_from(at).unwrap_or(0) + delta).clamp(0, len - 1),
            None if delta < 0 => len - 1,
            None => 0,
        };
        self.automation.bots.selected_item = usize::try_from(next)
            .ok()
            .and_then(|i| items.get(i))
            .map(|item| item.id.clone());
    }

    /// Back to the whole board: no card is selected.
    pub fn bots_back_to_items(&mut self) {
        self.automation.bots.selected_item = None;
    }

    pub fn bots_add_item(&mut self) {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return;
        };
        let title = self
            .app
            .settings_ui
            .text(SettingsField::BotItemAdd)
            .trim()
            .to_owned();
        let home = self.automation.bots.store.home_dir(&bot);
        let board = ItemsBoard::new(&home);
        match board.add(&title, "", "you", lumen_core::timeutil::now_secs()) {
            Ok(item) => {
                self.automation.bots.hub.note(
                    &bot.id,
                    lumen_bots::EventKind::Item,
                    format!("added: {}", item.title),
                );
                self.settings_set_text(SettingsField::BotItemAdd, "");
            }
            Err(problem) => self.settings_note(crate::i18n::tr_with(
                "korean.msg.cannot_add_the_item",
                &[("problem", &problem)],
            )),
        }
    }

    /// Move an item to its next status.
    pub fn bots_cycle_item(&mut self, id: &str) {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return;
        };
        let home = self.automation.bots.store.home_dir(&bot);
        let board = ItemsBoard::new(&home);
        let Some(current) = board.load().into_iter().find(|item| item.id == id) else {
            return;
        };
        let next = current.status.next();
        if board
            .set_status(id, next, lumen_core::timeutil::now_secs())
            .is_ok()
        {
            self.automation.bots.hub.note(
                &bot.id,
                lumen_bots::EventKind::Item,
                format!("{} -> {}", current.title, next.label()),
            );
        }
    }

    /// Put an item into the column `status` (a card dropped on that lane). True when it moved.
    pub fn bots_set_item_status(&mut self, id: &str, status: lumen_bots::ItemStatus) -> bool {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return false;
        };
        let home = self.automation.bots.store.home_dir(&bot);
        let board = ItemsBoard::new(&home);
        let Some(current) = board.load().into_iter().find(|item| item.id == id) else {
            return false;
        };
        if current.status == status {
            return false;
        }
        if board
            .set_status(id, status, lumen_core::timeutil::now_secs())
            .is_err()
        {
            return false;
        }
        self.automation.bots.hub.note(
            &bot.id,
            lumen_bots::EventKind::Item,
            format!("{} -> {}", current.title, status.label()),
        );
        true
    }

    pub fn bots_remove_item(&mut self, id: &str) {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return;
        };
        if !self.settings_confirm(Confirm::BotItemRemove(id.to_owned())) {
            return;
        }
        let home = self.automation.bots.store.home_dir(&bot);
        let _ = ItemsBoard::new(&home).remove(id);
        if self.automation.bots.selected_item.as_deref() == Some(id) {
            self.bots_select_item(None);
        }
    }

    // ---- look around -----------------------------------------------------------------------

    pub fn bots_set_look_around(&mut self, on: bool) {
        self.bots_edit(|bot| bot.look_around.enabled = on);
    }

    /// Save the look-around schedule and prompt fields.
    pub fn bots_commit_look_around(&mut self) {
        let schedule = self
            .app
            .settings_ui
            .text(SettingsField::BotLookSchedule)
            .trim()
            .to_owned();
        let prompt = self
            .app
            .settings_ui
            .text(SettingsField::BotLookPrompt)
            .trim()
            .to_owned();
        let schedule = if schedule.is_empty() {
            "0 9 * * 1-5".to_owned()
        } else {
            schedule
        };
        if lumen_workspace::automations::next_run_after(&schedule, 0).is_none() {
            self.settings_note(crate::i18n::tr(
                "korean.msg.enter_a_valid_schedule_such_as_0_9_1_5",
            ));
            return;
        }
        self.bots_edit(|bot| {
            bot.look_around.schedule = schedule;
            bot.look_around.prompt = prompt;
        });
    }

    /// Run a look-around now.
    pub fn bots_run_look_now(&mut self) {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return;
        };
        let prompt = if bot.look_around.prompt.trim().is_empty() {
            default_look_prompt()
        } else {
            bot.look_around.prompt.clone()
        };
        self.automation.bots.manager.run_look_around(
            &bot,
            "Look around",
            &prompt,
            lumen_core::timeutil::now_secs(),
        );
    }

    /// Report files of `bot`, newest first (file names under `reports/`).
    pub fn bots_look_reports(&self, bot: &Bot) -> Vec<String> {
        let dir = self.automation.bots.store.home_dir(bot).join("reports");
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .filter(|name| name.ends_with(".md"))
                    .collect()
            })
            .unwrap_or_default();
        names.sort_unstable_by(|a, b| b.cmp(a));
        names.truncate(5);
        names
    }

    pub fn bots_open_report(&mut self, bot: &Bot, name: &str) {
        if name.contains('/') || name.contains('\\') || name.contains("..") {
            return;
        }
        let path = self
            .automation
            .bots
            .store
            .home_dir(bot)
            .join("reports")
            .join(name);
        self.open_file(&path.to_string_lossy());
    }

    // ---- tools, MCP servers and PR watch ---------------------------------------------------

    pub fn bots_commit_tools(&mut self) {
        let tools = split_list(self.app.settings_ui.text(SettingsField::BotTools));
        self.bots_edit(|bot| bot.tools = tools);
    }

    pub fn bots_commit_mcp(&mut self) {
        let servers = split_list(self.app.settings_ui.text(SettingsField::BotMcpServers));
        self.bots_edit(|bot| bot.mcp_servers = servers);
    }

    /// MCP server names configured in the open bot's home `mcp.json`.
    pub fn bots_mcp_configured(&self) -> Vec<String> {
        let Some(bot) = self.automation.bots.selected_bot() else {
            return Vec::new();
        };
        let path = self
            .automation
            .bots
            .store
            .home_dir(bot)
            .join(lumen_bots::home::MCP_FILE);
        std::fs::read_to_string(path)
            .map(|text| {
                lumen_provider::parse_mcp_config(&text)
                    .servers
                    .into_iter()
                    .map(|server| server.name)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn bots_set_pr_watch(&mut self, on: bool) {
        self.bots_edit(|bot| bot.pr_watch.enabled = on);
    }

    pub fn bots_commit_pr_repos(&mut self) {
        let repos = split_list(self.app.settings_ui.text(SettingsField::BotPrRepos));
        if repos
            .iter()
            .any(|repo| repo.matches('/').count() != 1 || repo.contains(".."))
        {
            self.settings_note(crate::i18n::tr(
                "korean.msg.repositories_must_look_like_owner_name",
            ));
            return;
        }
        self.bots_edit(|bot| bot.pr_watch.repos = repos);
    }

    /// Store a pull-request polling token (empty clears it).
    pub fn bots_set_pr_token(&mut self, token: &str) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        let account = secrets::account(&bot_id, "pr_watch", "token");
        let token = token.trim();
        if token.is_empty() {
            let _ = self
                .automation
                .bots
                .secrets
                .delete(secrets::SERVICE, &account);
            self.settings_note(crate::i18n::tr("korean.msg.pull_request_token_cleared"));
        } else if self
            .automation
            .bots
            .secrets
            .put(secrets::SERVICE, &account, token)
            .is_ok()
        {
            self.settings_note(crate::i18n::tr("korean.msg.pull_request_token_saved"));
        }
    }

    // ---- group rooms -----------------------------------------------------------------------

    /// Rooms `bot_id` belongs to.
    pub fn bots_rooms_for(&self, bot_id: &str) -> Vec<GroupRoom> {
        self.automation
            .bots
            .rooms
            .iter()
            .filter(|room| room.bots.iter().any(|id| id == bot_id))
            .cloned()
            .collect()
    }

    /// Add the open bot to a new room on `connector` with the name and chat fields.
    pub fn bots_add_room(&mut self, connector: ConnectorKind) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        let name = self
            .app
            .settings_ui
            .text(SettingsField::BotRoomName)
            .trim()
            .to_owned();
        let chat = self
            .app
            .settings_ui
            .text(SettingsField::BotRoomChat)
            .trim()
            .to_owned();
        let room = GroupRoom {
            name,
            connector,
            chat,
            bots: vec![bot_id],
            mention_only: true,
            created_at: lumen_core::timeutil::now_secs(),
            ..GroupRoom::default()
        };
        let mut rooms = self.automation.bots.rooms.clone();
        match self
            .automation
            .bots
            .room_store
            .add(&mut rooms, room, &self.automation.bots.bots)
        {
            Ok(saved) => {
                self.automation.bots.rooms = rooms;
                self.settings_set_text(SettingsField::BotRoomName, "");
                self.settings_set_text(SettingsField::BotRoomChat, "");
                self.automation.bots.hub.note(
                    &saved.bots[0],
                    lumen_bots::EventKind::Started,
                    format!("group room {} ({})", saved.name, saved.connector.title()),
                );
                self.automation.bots.sync();
            }
            Err(problem) => self.settings_note(crate::i18n::tr_with(
                "korean.msg.cannot_add_the_room",
                &[("problem", &problem)],
            )),
        }
    }

    /// Delete a room for every member (two presses).
    pub fn bots_remove_room(&mut self, id: &str) {
        if !self.settings_confirm(Confirm::BotRoomRemove(id.to_owned())) {
            return;
        }
        let mut rooms = self.automation.bots.rooms.clone();
        if self
            .automation
            .bots
            .room_store
            .remove(&mut rooms, id)
            .is_ok()
        {
            self.automation.bots.rooms = rooms;
            if matches!(&self.automation.bots.page, BotPage::Members(open) if open == id) {
                self.automation.bots.page = BotPage::default();
            }
            self.automation.bots.sync();
        }
    }

    /// The open bot leaves a room (two presses); the room goes with its last member.
    pub fn bots_leave_room(&mut self, id: &str) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        let Some(room) = self.bots_room(id) else {
            return;
        };
        if room.bots.len() <= 1 {
            self.bots_remove_room(id);
            return;
        }
        if !self.settings_confirm(Confirm::BotRoomRemove(id.to_owned())) {
            return;
        }
        self.bots_edit_room(id, |room| room.bots.retain(|member| *member != bot_id));
    }

    // ---- webhooks --------------------------------------------------------------------------

    /// The companion path a provider posts to.
    #[must_use]
    pub fn bots_webhook_path(&self, bot: &Bot, hook: &WebhookConfig) -> String {
        format!("/api/bots/webhooks/{}/{}", bot.id, hook.id)
    }

    /// The full address of a hook: the companion's reachable one when there is one, else this
    /// computer's. Neither is on the public internet by itself.
    #[must_use]
    pub fn bots_webhook_url(&self, bot: &Bot, hook: &WebhookConfig) -> String {
        let mobile = &self.app.settings_ui.mobile;
        let base = mobile
            .share_base_url()
            .unwrap_or_else(|| format!("http://127.0.0.1:{}", mobile.port()));
        format!("{base}{}", self.bots_webhook_path(bot, hook))
    }

    pub fn bots_copy_webhook_url(&mut self, url: &str) {
        self.copy_text(url, &crate::i18n::tr("phone.webhook_address"));
    }

    /// Add a webhook for the open bot using the signing secret in the field.
    pub fn bots_add_webhook(&mut self, provider: WebhookProvider) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        let secret = self
            .app
            .settings_ui
            .text(SettingsField::BotWebhookSecret)
            .trim()
            .to_owned();
        if secret.len() < 8 {
            self.settings_note(crate::i18n::tr(
                "korean.msg.enter_a_signing_secret_of_at_least_8_cha",
            ));
            return;
        }
        let hook_id = lumen_bots::webhooks::new_hook_id();
        if self
            .automation
            .bots
            .secrets
            .put(
                secrets::SERVICE,
                &secrets::account(&bot_id, "webhook", &hook_id),
                &secret,
            )
            .is_err()
        {
            self.settings_note(crate::i18n::tr("korean.msg.cannot_save_the_secret"));
            return;
        }
        self.settings_set_text(SettingsField::BotWebhookSecret, "");
        self.bots_edit(|bot| {
            bot.webhooks.push(WebhookConfig {
                id: hook_id.clone(),
                provider,
                enabled: true,
                events: Vec::new(),
            });
        });
        self.settings_note(crate::i18n::tr_with(
            "korean.msg.webhook_added_posts_to_api_bots_webhooks",
            &[
                ("provider", &provider.title()),
                ("bot_id", &bot_id),
                ("hook_id", &hook_id),
            ],
        ));
    }

    pub fn bots_remove_webhook(&mut self, hook_id: &str) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        if !self.settings_confirm(Confirm::BotWebhookRemove(hook_id.to_owned())) {
            return;
        }
        let _ = self.automation.bots.secrets.delete(
            secrets::SERVICE,
            &secrets::account(&bot_id, "webhook", hook_id),
        );
        self.bots_edit(|bot| bot.webhooks.retain(|hook| hook.id != hook_id));
    }

    // ---- home chat as a Lumen session ------------------------------------------------------

    /// Open (or continue) the bot's home chat as a chat session in the chat view.
    pub fn bots_open_home_chat(&mut self, bot_id: &str) {
        self.bots_mark_seen(bot_id);
        let Some(bot) = self
            .automation
            .bots
            .bots
            .iter()
            .find(|bot| bot.id == bot_id)
            .cloned()
        else {
            return;
        };
        let cwd = match lumen_bots::runner::resolve_cwd(&self.automation.bots.store, &bot) {
            Ok(cwd) => cwd,
            Err(problem) => {
                self.settings_note(crate::i18n::tr_with(
                    "korean.msg.cannot_open_the_chat",
                    &[("problem", &problem)],
                ));
                return;
            }
        };
        if self.ws.cwd != cwd {
            self.set_workspace(&cwd);
        }
        self.close_page();
        if !bot.home_session.is_empty()
            && let Some(index) = self
                .chats
                .sessions
                .iter()
                .position(|session| session.id == bot.home_session)
        {
            self.select_session(index);
            self.home();
            return;
        }
        self.new_session();
        let Some(session_id) = self.active_session().map(|session| session.id.clone()) else {
            return;
        };
        if let Some(session) = self.active_session_mut() {
            session.title = format!("{} chat", bot.name);
        }
        if let Some(found) = self
            .automation
            .bots
            .bots
            .iter_mut()
            .find(|b| b.id == bot_id)
        {
            found.home_session = session_id.clone();
        }
        self.automation.bots.save_bots();
        self.automation
            .bots
            .hub
            .note(bot_id, lumen_bots::EventKind::Command, "home chat opened");
        self.home();
        self.save();
    }

    // ---- connectors ------------------------------------------------------------------------

    /// Open or close the setup form of a connector; opening fills the allow-list fields.
    pub fn bots_toggle_connector_form(&mut self, kind: ConnectorKind) {
        if self.automation.bots.connector_open == Some(kind) {
            self.automation.bots.connector_open = None;
            return;
        }
        self.automation.bots.connector_open = Some(kind);
        let config = self
            .automation
            .bots
            .selected_bot()
            .and_then(|bot| bot.connector(kind).cloned())
            .unwrap_or_else(|| ConnectorConfig::new(kind));
        self.settings_set_text(SettingsField::BotChats, &config.allowed_chats.join(", "));
        self.settings_set_text(SettingsField::BotUsers, &config.allowed_users.join(", "));
        self.settings_set_text(SettingsField::BotTokenA, "");
        self.settings_set_text(SettingsField::BotTokenB, "");
        self.settings_set_text(SettingsField::BotTokenC, "");
    }

    /// Save the connector form: new tokens go to the secret store, the allow-lists to the bot.
    pub fn bots_save_connector(&mut self, kind: ConnectorKind) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        for (field_id, (name, _)) in [
            SettingsField::BotTokenA,
            SettingsField::BotTokenB,
            SettingsField::BotTokenC,
        ]
        .into_iter()
        .zip(kind.secret_fields())
        {
            let value = self.app.settings_ui.text(field_id).trim().to_owned();
            if !value.is_empty() {
                let _ = self.automation.bots.secrets.put(
                    secrets::SERVICE,
                    &secrets::account(&bot_id, kind.slug(), name),
                    &value,
                );
                self.settings_set_text(field_id, "");
            }
        }
        let has_token = kind
            .secret_fields()
            .iter()
            .any(|(name, _)| self.bots_has_secret(&bot_id, kind, name));
        if !has_token && !kind.secret_fields().is_empty() {
            self.settings_note(crate::i18n::tr(
                "korean.msg.paste_the_token_first_then_save",
            ));
            return;
        }
        let chats = split_list(self.app.settings_ui.text(SettingsField::BotChats));
        let users = split_list(self.app.settings_ui.text(SettingsField::BotUsers));
        self.bots_edit(|bot| {
            let config = bot.ensure_connector(kind);
            config.enabled = true;
            config.allowed_chats = chats;
            config.allowed_users = users;
        });
        self.automation.bots.restart_host(&bot_id);
        self.automation.bots.sync();
    }

    /// Point a connector at another API base (a self-hosted gateway). Only `https`, or `http` on
    /// this computer, is accepted. An empty text restores the real service.
    pub fn bots_set_connector_endpoint(&mut self, kind: ConnectorKind, url: &str) -> bool {
        let url = url.trim().trim_end_matches('/').to_owned();
        if !url.is_empty() && lumen_bots::connector::validate_endpoint(&url).is_err() {
            self.settings_note(crate::i18n::tr(
                "korean.msg.an_endpoint_must_be_https_or_http_on_thi",
            ));
            return false;
        }
        self.bots_edit(|bot| bot.ensure_connector(kind).endpoint = url);
        true
    }

    /// Remove a connector and its saved tokens.
    pub fn bots_remove_connector(&mut self, kind: ConnectorKind) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        if !self.settings_confirm(Confirm::BotConnectorRemove(format!(
            "{bot_id}/{}",
            kind.slug()
        ))) {
            return;
        }
        for (name, _) in kind.secret_fields() {
            let _ = self.automation.bots.secrets.delete(
                secrets::SERVICE,
                &secrets::account(&bot_id, kind.slug(), name),
            );
        }
        self.bots_edit(|bot| bot.connectors.retain(|c| c.kind != kind));
        self.automation.bots.connector_open = None;
    }

    /// Allow the person behind an access request.
    pub fn bots_allow_request(&mut self, request: &AccessRequest) {
        let (kind, user, bot_id) = (
            request.connector,
            request.user.clone(),
            request.bot_id.clone(),
        );
        if let Some(bot) = self
            .automation
            .bots
            .bots
            .iter_mut()
            .find(|bot| bot.id == bot_id)
        {
            let config = bot.ensure_connector(kind);
            if !config.allowed_users.contains(&user) {
                config.allowed_users.push(user.clone());
            }
        }
        self.automation
            .bots
            .hub
            .resolve_access(&bot_id, kind, &user);
        self.automation.bots.save_bots();
        self.automation.bots.restart_host(&bot_id);
        self.automation.bots.sync();
    }

    /// Decline the person behind an access request without allowing them.
    pub fn bots_deny_request(&mut self, request: &AccessRequest) {
        let (kind, user, bot_id) = (
            request.connector,
            request.user.clone(),
            request.bot_id.clone(),
        );
        self.automation
            .bots
            .hub
            .resolve_access(&bot_id, kind, &user);
        self.automation.bots.save_bots();
        self.automation.bots.sync();
    }

    // ---- schedules -------------------------------------------------------------------------

    /// Add a schedule from the cron and prompt fields (created turned off).
    pub fn bots_add_schedule(&mut self) {
        let cron = self
            .app
            .settings_ui
            .text(SettingsField::BotCron)
            .trim()
            .to_owned();
        let prompt = self
            .app
            .settings_ui
            .text(SettingsField::BotPrompt)
            .trim()
            .to_owned();
        if prompt.is_empty() || lumen_workspace::automations::next_run_after(&cron, 0).is_none() {
            self.settings_note(crate::i18n::tr(
                "korean.msg.enter_a_prompt_and_a_valid_schedule_such",
            ));
            return;
        }
        let label: String = prompt.chars().take(40).collect();
        self.bots_edit(|bot| {
            bot.schedules.push(BotSchedule {
                id: format!("sch_{}", bot.schedules.len() + 1),
                label,
                schedule: cron,
                prompt,
                enabled: false,
                last_run: 0,
            });
        });
        self.settings_set_text(SettingsField::BotPrompt, "");
    }

    pub fn bots_set_schedule_enabled(&mut self, id: &str, on: bool) {
        self.bots_edit(|bot| {
            if let Some(item) = bot.schedules.iter_mut().find(|s| s.id == id) {
                item.enabled = on;
                item.last_run = lumen_core::timeutil::now_secs();
            }
        });
    }

    pub fn bots_remove_schedule(&mut self, id: &str) {
        if !self.settings_confirm(Confirm::BotScheduleRemove(id.to_owned())) {
            return;
        }
        self.bots_edit(|bot| bot.schedules.retain(|s| s.id != id));
    }

    /// Run a schedule's prompt now ("Look now").
    pub fn bots_run_schedule_now(&mut self, id: &str) {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return;
        };
        if let Some(item) = bot.schedules.iter().find(|s| s.id == id) {
            self.automation
                .bots
                .manager
                .run_now(&bot, &item.id, &item.label, &item.prompt);
        }
    }

    // ---- templates dialog ------------------------------------------------------------------

    /// Open the New bot dialog with empty Name and Purpose fields.
    pub fn bots_open_new(&mut self) {
        self.automation.bots.new_open = true;
        self.automation.bots.new_avatar = 0;
        self.settings_set_text(SettingsField::BotNewName, "");
        self.settings_set_text(SettingsField::BotNewPurpose, "");
        self.settings_focus_field(SettingsField::BotNewName);
    }

    /// Close the New bot dialog.
    pub fn bots_close_new(&mut self) {
        self.automation.bots.new_open = false;
        self.settings_blur();
    }

    /// Create a bot from the New bot dialog (Name + Purpose written as instructions).
    pub fn bots_create_draft(&mut self) -> Option<String> {
        let name = self
            .app
            .settings_ui
            .text(SettingsField::BotNewName)
            .trim()
            .to_owned();
        let purpose = self
            .app
            .settings_ui
            .text(SettingsField::BotNewPurpose)
            .trim()
            .to_owned();
        let now = lumen_core::timeutil::now_secs();
        let mut list = std::mem::take(&mut self.automation.bots.bots);
        let korean = self.lang() == crate::Language::Ko;
        let created = self
            .automation
            .bots
            .store
            .create_in(&mut list, &name, None, now, korean);
        match created {
            Ok(mut bot) => {
                let avatar = self.automation.bots.new_avatar;
                let has_purpose = !purpose.is_empty();
                if has_purpose {
                    bot.instructions = purpose;
                }
                if avatar > 0 {
                    bot.avatar = format!("blob:{avatar:02}");
                }
                if has_purpose || avatar > 0 {
                    if let Some(stored) = list.iter_mut().find(|b| b.id == bot.id) {
                        stored.instructions = bot.instructions.clone();
                        stored.avatar = bot.avatar.clone();
                    }
                    if let Err(err) = self.automation.bots.store.save(&list) {
                        self.automation.bots.bots = list;
                        self.settings_note(crate::i18n::tr_with(
                            "korean.msg.cannot_save_the_bot",
                            &[("err", &err)],
                        ));
                        return None;
                    }
                }
                self.automation.bots.bots = list;
                self.automation.bots.new_open = false;
                self.automation.bots.templates.open = false;
                self.automation.bots.sync();
                self.bots_open(Some(&bot.id));
                Some(bot.id)
            }
            Err(err) => {
                self.automation.bots.bots = list;
                self.settings_note(crate::i18n::tr_with(
                    "korean.msg.cannot_create_the_bot",
                    &[("err", &err)],
                ));
                None
            }
        }
    }

    pub(crate) fn bots_new_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        if !self.automation.bots.new_open {
            return false;
        }
        if matches!(key, lumen_input::KeyInput::Escape) {
            self.bots_close_new();
            return true;
        }
        if matches!(key, lumen_input::KeyInput::Enter)
            && matches!(
                self.settings_ui().focus(),
                Some(SettingsField::BotNewName | SettingsField::BotNewPurpose)
            )
        {
            self.bots_create_draft();
            return true;
        }
        false
    }

    pub fn bots_open_templates(&mut self) {
        self.automation.bots.templates = TemplatesUi {
            open: true,
            category: None,
            selected: templates::TEMPLATES.first().map(|t| t.id),
            scroll: 0.0,
        };
        self.settings_set_text(SettingsField::BotTemplateSearch, "");
        self.settings_focus_field(SettingsField::BotTemplateSearch);
    }

    pub fn bots_close_templates(&mut self) {
        self.automation.bots.templates.open = false;
        self.settings_blur();
    }

    pub fn bots_set_template_category(&mut self, category: Option<Category>) {
        self.automation.bots.templates.category = category;
        self.automation.bots.templates.scroll = 0.0;
    }

    pub fn bots_select_template(&mut self, id: &'static str) {
        self.automation.bots.templates.selected = Some(id);
    }

    /// Create a bot from the highlighted template.
    pub fn bots_use_selected_template(&mut self) {
        if let Some(id) = self.automation.bots.templates.selected {
            self.bots_create(id);
        }
    }

    /// "From a link": bot packages arrive as files, so point the user at the import path.
    pub fn bots_link_hint(&mut self) {
        self.settings_note(crate::i18n::tr(
            "korean.msg.bot_packages_are_shared_as_files_copy_th",
        ));
    }

    /// Wheel over the templates dialog: scroll its list and keep the event from the page behind.
    pub(crate) fn bots_templates_wheel(&mut self, delta: f32) -> bool {
        if !self.automation.bots.templates.open {
            return false;
        }
        self.automation.bots.templates.scroll =
            (self.automation.bots.templates.scroll - delta).clamp(0.0, 4_000.0);
        true
    }

    /// Keys while the templates dialog is open: Escape closes it; the search field keeps the rest.
    pub(crate) fn bots_templates_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        if !self.automation.bots.templates.open {
            return false;
        }
        if matches!(key, lumen_input::KeyInput::Escape) {
            self.bots_close_templates();
            return true;
        }
        false
    }

    /// Enter in one of the bot page's text fields.
    pub(crate) fn bots_field_enter(&mut self, field: SettingsField) {
        match field {
            SettingsField::BotName => self.bots_commit_name(),
            SettingsField::BotInstructions => self.bots_commit_instructions(),
            SettingsField::BotMemoryAdd => self.bots_memory_add(),
            SettingsField::BotScopePath => {
                let kind = match self.automation.bots.selected_bot().map(|bot| &bot.scope) {
                    Some(BotScope::Project { .. }) => 1,
                    Some(BotScope::Worktree { .. }) => 2,
                    _ => 0,
                };
                self.bots_set_scope(kind);
            }
            SettingsField::BotCron | SettingsField::BotPrompt => self.bots_add_schedule(),
            SettingsField::BotItemAdd => self.bots_add_item(),
            SettingsField::BotItemTitle | SettingsField::BotItemDetail => self.bots_save_item(),
            SettingsField::BotItemComment => self.bots_add_item_comment(),
            SettingsField::BotItemLink => self.bots_add_item_link(),
            SettingsField::BotItemDue => self.bots_set_item_due(),
            SettingsField::BotLookSchedule | SettingsField::BotLookPrompt => {
                self.bots_commit_look_around()
            }
            SettingsField::BotRoomName | SettingsField::BotRoomChat => {
                let connector = self
                    .automation
                    .bots
                    .selected_bot()
                    .and_then(|bot| bot.connectors.iter().find(|c| c.enabled).map(|c| c.kind))
                    .unwrap_or(ConnectorKind::Telegram);
                self.bots_add_room(connector);
            }
            SettingsField::BotTools => self.bots_commit_tools(),
            SettingsField::BotMcpServers => self.bots_commit_mcp(),
            SettingsField::BotPrRepos => self.bots_commit_pr_repos(),
            SettingsField::BotPrToken => {
                let token = self
                    .app
                    .settings_ui
                    .text(SettingsField::BotPrToken)
                    .to_owned();
                self.bots_set_pr_token(&token);
                self.settings_set_text(SettingsField::BotPrToken, "");
            }
            SettingsField::BotWebhookSecret => {}
            SettingsField::BotAvatarPath => {
                self.bots_apply_avatar_field();
            }
            SettingsField::BotUsers | SettingsField::BotChats
                if matches!(self.automation.bots.page, BotPage::WhoCanAsk(_)) =>
            {
                if let BotPage::WhoCanAsk(kind) = self.automation.bots.page {
                    if field == SettingsField::BotUsers {
                        self.bots_allow_people(kind);
                    } else {
                        self.bots_allow_chats(kind);
                    }
                }
            }
            SettingsField::BotChats
            | SettingsField::BotUsers
            | SettingsField::BotTokenA
            | SettingsField::BotTokenB
            | SettingsField::BotTokenC => {
                if let Some(kind) = self.automation.bots.connector_open {
                    self.bots_save_connector(kind);
                }
            }
            _ => {}
        }
        if field != SettingsField::BotTemplateSearch {
            self.settings_blur();
        }
    }

    // ---- polling ---------------------------------------------------------------------------

    /// Run due schedules and notice status changes; true when the screen needs a redraw.
    pub(crate) fn bots_tick(&mut self) -> bool {
        if let Some(reason) = self.automation.bots.save_error.take() {
            self.report_save::<(), _>(Err(reason));
            return true;
        }
        if self
            .automation
            .bots
            .last_poll
            .is_some_and(|at| at.elapsed() < POLL)
        {
            return false;
        }
        self.automation.bots.last_poll = Some(Instant::now());
        if self.automation.bots.take_over() {
            // Automations due before this minute already ran in the process that left.
            self.host.external.automation_cursor_minute = lumen_core::timeutil::now_secs() / 60;
        }
        if self.automation.bots.refresh_from_disk() {
            self.automation.automations = lumen_workspace::automations::load(&self.host.data_dir);
        }
        if self.automation.bots.bots.is_empty() {
            return false;
        }
        self.automation.bots.refresh_logs();
        if !self.automation.bots.scene {
            self.bots_baseline_seen();
        }
        let now = lumen_core::timeutil::now_secs();
        let mut dirty = false;
        let runs = self.automation.bots.prefs.enabled && self.automation.bots.runs_services();
        if runs
            && self
                .automation
                .bots
                .manager
                .tick(&mut self.automation.bots.bots, now)
        {
            dirty = true;
        }
        if runs && self.automation.bots.service_due(now) {
            dirty = true;
        }
        if dirty {
            self.automation.bots.save_bots();
        }
        if !self.automation.bots.scene {
            for (title, body) in self.automation.bots.take_notices() {
                crate::os::notify_desktop(&title, &body);
            }
        }
        self.automation.bots.refresh_fingerprint()
    }
}

impl BotsUi {
    /// Desktop notifications (title, body) for events and access requests seen since the last
    /// poll; records what was seen.
    fn take_notices(&mut self) -> Vec<(String, String)> {
        let mut notices = Vec::new();
        let mut marks = std::collections::HashMap::new();
        for bot in &self.bots {
            let event_count = self.hub.event_count(Some(&bot.id));
            let access_count = self.hub.access_request_count(&bot.id);
            if let Some(&(seen_events, seen_access)) = self.notify_marks.get(&bot.id)
                && bot.notifications
            {
                if access_count > seen_access && bot.notify_needs_permission {
                    notices.push((
                        crate::i18n::tr_with("korean.msg.needs_permission", &[("a1", &bot.name)]),
                        crate::i18n::tr("korean.msg.open_lumen_to_review_the_request"),
                    ));
                }
                if event_count > seen_events {
                    let events = self.hub.events(Some(&bot.id));
                    let fresh = events.iter().skip(seen_events);
                    let mut failed = false;
                    let mut finished = false;
                    for event in fresh {
                        match event.kind {
                            lumen_bots::EventKind::Error => failed = true,
                            lumen_bots::EventKind::ScheduleRun
                            | lumen_bots::EventKind::Item
                            | lumen_bots::EventKind::Tidy => finished = true,
                            _ => {}
                        }
                    }
                    if failed && bot.notify_could_not_finish {
                        notices.push((
                            format!("{} couldn't finish", bot.name),
                            crate::i18n::tr("korean.msg.open_lumen_to_see_what_happened"),
                        ));
                    }
                    if finished && bot.notify_task_complete {
                        notices.push((
                            crate::i18n::tr_with(
                                "korean.msg.finished_a_task",
                                &[("a1", &bot.name)],
                            ),
                            crate::i18n::tr("korean.msg.open_lumen_for_the_result"),
                        ));
                    }
                }
            }
            marks.insert(bot.id.clone(), (event_count, access_count));
        }
        self.notify_marks = marks;
        notices
    }

    /// True when the bots' visible status changed since the last call.
    fn refresh_fingerprint(&mut self) -> bool {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for bot in &self.bots {
            bot.id.hash(&mut hasher);
            self.manager.statuses(&bot.id).hash(&mut hasher);
            self.hub.event_count(Some(&bot.id)).hash(&mut hasher);
            self.hub.access_request_count(&bot.id).hash(&mut hasher);
            self.manager.active_conversations(&bot.id).hash(&mut hasher);
            self.activity.logs.get(&bot.id).hash(&mut hasher);
        }
        let fingerprint = hasher.finish();
        let changed = fingerprint != self.fingerprint;
        self.fingerprint = fingerprint;
        changed
    }
}

// ---- scenes ------------------------------------------------------------------------------------

impl State {
    /// Two fixed bots, held in memory only, so scenes render the same on every run.
    fn scene_bots_seed(&mut self) {
        self.automation.bots.prefs.enabled = true;
        self.automation.bots.scene = true;
        let mut cos = Bot {
            id: "bot_scene_cos".to_owned(),
            name: "CoS".to_owned(),
            folder: "cos".to_owned(),
            ..Bot::default()
        };
        cos.connectors
            .push(ConnectorConfig::new(ConnectorKind::Telegram));
        let review = Bot {
            id: "bot_scene_review".to_owned(),
            name: "Pull request review".to_owned(),
            folder: "pull-request-review".to_owned(),
            template: "pr-review".to_owned(),
            ..Bot::default()
        };
        self.automation.bots.bots = vec![cos, review];
    }

    /// `list`, `page` and `templates`: the Bots pane, one bot's page and the templates dialog.
    pub(crate) fn scene_bots(&mut self, kind: &str) {
        self.scene_bots_seed();
        match kind {
            "page" => {
                self.automation.bots.selected = Some("bot_scene_cos".to_owned());
                self.automation.bots.connector_open = Some(ConnectorKind::Telegram);
                self.show_settings_pane(SettingsPane::Bots);
                self.settings_set_text(SettingsField::BotName, "CoS");
            }
            "who" => {
                self.automation.bots.selected = Some("bot_scene_cos".to_owned());
                if let Some(config) = self
                    .automation
                    .bots
                    .bots
                    .first_mut()
                    .and_then(|bot| bot.connectors.first_mut())
                {
                    config.allowed_users = vec!["42".to_owned(), "77".to_owned()];
                    config.allowed_chats = vec!["-100200300".to_owned()];
                }
                self.show_settings_pane(SettingsPane::Bots);
                self.bots_go(BotPage::WhoCanAsk(ConnectorKind::Telegram));
            }
            "members" => {
                self.automation.bots.selected = Some("bot_scene_cos".to_owned());
                self.automation.bots.rooms = vec![GroupRoom {
                    id: "room_scene_ops".to_owned(),
                    name: "Ops".to_owned(),
                    connector: ConnectorKind::Telegram,
                    chat: "-100200300".to_owned(),
                    bots: vec!["bot_scene_cos".to_owned()],
                    mention_only: true,
                    created_at: 1,
                }];
                self.show_settings_pane(SettingsPane::Bots);
                self.bots_go(BotPage::Members("room_scene_ops".to_owned()));
            }
            "item" => {
                self.automation.bots.selected = Some("bot_scene_cos".to_owned());
                if let Some(bot) = self.automation.bots.selected_bot().cloned() {
                    let item = Item {
                        id: "itm_scene".to_owned(),
                        title: "Review PR #412".to_owned(),
                        detail: "Read the diff and list the risks".to_owned(),
                        source: "you".to_owned(),
                        created_at: 1_767_225_600,
                        updated_at: 1_767_312_000,
                        assignee: "CoS".to_owned(),
                        due: 1_769_904_000,
                        links: vec!["https://github.com/owner/repo/pull/412".to_owned()],
                        comments: vec![lumen_bots::items::ItemComment {
                            at: 1_767_312_000,
                            author: "you".to_owned(),
                            text: "Looks good, merge it".to_owned(),
                        }],
                        ..Item::default()
                    };
                    let home = self.automation.bots.store.home_dir(&bot);
                    let _ = ItemsBoard::new(&home).save(&[item]);
                }
                self.show_settings_pane(SettingsPane::Bots);
                self.bots_select_item(Some("itm_scene"));
            }
            "templates" => {
                self.home();
                self.bots_open_templates();
                self.settings_blur();
            }
            "sidebar" => self.scene_sidebar_bots(),
            _ => self.show_settings_pane(SettingsPane::Bots),
        }
    }
}

/// Name, latest message, minutes since, answering now, unread.
const SCENE_SIDEBAR: [(&str, &str, u64, bool, bool); 7] = [
    ("Triage Bot", "Fix is ready in #418", 1, false, false),
    ("Review Bot", "Reviewing PR #418", 1, true, false),
    ("On-call Bot", "Errors back to normal", 6, false, false),
    ("Release Bot", "v2.8 notes are ready", 12, false, true),
    ("Deps Bot", "Updating 4 packages", 3, true, false),
    ("Support Bot", "Answered 3 in #help", 25, false, false),
    ("Docs Bot", "Updated checkout guide", 120, false, false),
];

impl State {
    /// Several bots at work, one expanded, above a project, with the usage footer.
    fn scene_sidebar_bots(&mut self) {
        const NOW: u64 = 1_797_781_320;
        self.pin_scene_clock(NOW);
        let summary = |title: &str, preview: &str, minutes: u64| lumen_bots::ConversationSummary {
            title: title.to_owned(),
            preview: preview.to_owned(),
            last_at: NOW - minutes * 60,
            from_bot: true,
        };
        self.automation.bots.bots.clear();
        for (index, (name, preview, minutes, working, unread)) in
            SCENE_SIDEBAR.into_iter().enumerate()
        {
            let id = format!("bot_scene_{index}");
            self.automation.bots.bots.push(Bot {
                id: id.clone(),
                name: name.to_owned(),
                folder: id.clone(),
                ..Bot::default()
            });
            let mut logs = vec![("home".to_owned(), summary("", preview, minutes))];
            if index == 0 {
                logs.push((
                    "slack-C1-1".to_owned(),
                    summary("Flaky login test", "Retried twice", 35),
                ));
                self.automation.bots.open_chats = vec![id.clone()];
            }
            if working {
                self.automation
                    .bots
                    .activity
                    .scene_working
                    .insert(id.clone(), vec!["home".to_owned()]);
            }
            let seen = if unread { 0 } else { NOW };
            self.automation.bots.prefs.seen.insert(id.clone(), seen);
            self.automation.bots.activity.logs.insert(id, logs);
        }
        self.home();
        // The made-up project has no files to list.
        self.layout.inspector_open = false;
        // The open project's card counts its chat's age too.
        let four_minutes_ago = lumen_core::timeutil::now_secs().saturating_sub(240);
        if let Some(session) = self.active_session_mut() {
            session.updated = four_minutes_ago;
        }
        self.seed_scene_project();
        self.seed_scene_usage(NOW);
    }
}

#[cfg(test)]
mod safe_mode_tests {
    #[test]
    fn safe_mode_runs_no_bot_connectors() {
        assert!(super::background_allowed(true, false));
        assert!(!super::background_allowed(true, true));
    }
}
