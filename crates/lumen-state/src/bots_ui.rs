//! Bots in the app: the bot list, the Bots settings pane, the templates dialog and the live
//! connectors. The model, home folders, memory, connectors and routing live in `lumen-bots`;
//! this module holds the UI state and the `State::bots_*` actions the view calls.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lumen_bots::connector::ConnectorStatus;
use lumen_bots::memory::{Fact, HistoryEntry, MemoryFiles};
use lumen_bots::model::{Bot, BotMode, BotSchedule, BotScope, ConnectorConfig, ConnectorKind};
use lumen_bots::secrets::{self, FileSecretStore, SecretStore};
use lumen_bots::templates::{self, Category, Template};
use lumen_bots::{AccessRequest, BotEvent, BotManager, BotStore, HostDeps, Hub, ProviderRunner};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::settings::{Confirm, SettingsField, SettingsPane};

/// How often the connectors and schedules are looked at.
const POLL: Duration = Duration::from_millis(700);

/// Global bot preferences (`<data>/bots/prefs.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotPrefs {
    pub enabled: bool,
    pub confirm_agent_switch: bool,
    pub queue_followups: bool,
    pub cleanup_finished: bool,
}

impl Default for BotPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            confirm_agent_switch: true,
            queue_followups: false,
            cleanup_finished: true,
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
    secrets: Arc<FileSecretStore>,
    manager: BotManager,
    hub: Arc<Hub>,
    pub(crate) bots: Vec<Bot>,
    pub(crate) prefs: BotPrefs,
    pub(crate) selected: Option<String>,
    pub(crate) templates: TemplatesUi,
    pub(crate) connector_open: Option<ConnectorKind>,
    /// Set by the scene builders: show data-relative paths so renders are identical everywhere.
    scene: bool,
    last_poll: Option<Instant>,
    fingerprint: String,
    prefs_path: PathBuf,
}

impl std::fmt::Debug for BotsUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BotsUi")
            .field("bots", &self.bots.len())
            .finish_non_exhaustive()
    }
}

impl BotsUi {
    pub(crate) fn new(
        data_dir: &std::path::Path,
        providers: Arc<lumen_provider::ProviderRegistry>,
    ) -> Self {
        let root = data_dir.join("bots");
        let store = BotStore::new(root.clone());
        let secrets = Arc::new(FileSecretStore::new(root.join("secrets.json")));
        let hub = Arc::new(Hub::default());
        let deps = HostDeps {
            store: store.clone(),
            secrets: Arc::<FileSecretStore>::clone(&secrets),
            runner: Arc::new(ProviderRunner::new(providers, None)),
            hub: Arc::clone(&hub),
            state_dir: Some(root.join("state")),
            poll_secs: 25,
        };
        let prefs_path = root.join("prefs.json");
        let prefs = std::fs::read_to_string(&prefs_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let bots = store.load();
        let mut ui = Self {
            store,
            secrets,
            manager: BotManager::new(deps),
            hub,
            bots,
            prefs,
            selected: None,
            templates: TemplatesUi::default(),
            connector_open: None,
            scene: false,
            last_poll: None,
            fingerprint: String::new(),
            prefs_path,
        };
        ui.sync();
        ui
    }

    fn sync(&mut self) {
        self.manager.sync(&self.bots, self.prefs.enabled);
    }

    fn save_bots(&self) {
        let _ = self.store.save(&self.bots);
    }

    fn save_prefs(&self) {
        if let Some(parent) = self.prefs_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.prefs) {
            let _ = lumen_core::fsutil::write_private(&self.prefs_path, text);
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

    /// Whether bots are turned on.
    pub fn bots_enabled(&self) -> bool {
        self.bots.prefs.enabled
    }

    /// The global bot preferences.
    pub fn bots_prefs(&self) -> &BotPrefs {
        &self.bots.prefs
    }

    /// Every bot, in creation order.
    pub fn bots_list(&self) -> &[Bot] {
        &self.bots.bots
    }

    /// The bot whose page is open.
    pub fn bots_selected(&self) -> Option<&Bot> {
        self.bots.selected_bot()
    }

    /// Rows for the sidebar Bots section (empty when bots are off or none exist).
    pub fn bots_sidebar_rows(&self) -> Vec<BotRow> {
        if !self.bots.prefs.enabled {
            return Vec::new();
        }
        self.bots
            .bots
            .iter()
            .map(|bot| BotRow {
                id: bot.id.clone(),
                name: bot.name.clone(),
                running: self.bots.manager.is_running(&bot.id),
                paused: bot.paused,
            })
            .collect()
    }

    /// The bot's home folder.
    pub fn bots_home_dir(&self, bot: &Bot) -> PathBuf {
        self.bots.store.home_dir(bot)
    }

    /// The home folder as shown on the page: the full path, or a data-relative one in scenes.
    pub fn bots_home_label(&self, bot: &Bot) -> String {
        if self.bots.scene {
            format!("bots/{}", bot.folder)
        } else {
            self.bots.store.home_dir(bot).to_string_lossy().into_owned()
        }
    }

    /// Live status of each enabled connector of `bot_id`.
    pub fn bots_connector_status(&self, bot_id: &str, kind: ConnectorKind) -> ConnectorStatus {
        self.bots
            .manager
            .statuses(bot_id)
            .into_iter()
            .find(|(k, _)| *k == kind)
            .map_or(ConnectorStatus::Stopped, |(_, status)| status)
    }

    /// Whether a token is saved for one secret field of a connector.
    pub fn bots_has_secret(&self, bot_id: &str, kind: ConnectorKind, field: &str) -> bool {
        self.bots
            .secrets
            .get(
                secrets::SERVICE,
                &secrets::account(bot_id, kind.slug(), field),
            )
            .ok()
            .flatten()
            .is_some_and(|value| !value.is_empty())
    }

    /// People who asked a bot without being allowed.
    pub fn bots_access_requests(&self, bot_id: &str) -> Vec<AccessRequest> {
        self.bots.hub.access_requests(bot_id)
    }

    /// Recent activity of one bot, newest first.
    pub fn bots_events(&self, bot_id: &str) -> Vec<BotEvent> {
        let mut events = self.bots.hub.events(Some(bot_id));
        events.reverse();
        events.truncate(12);
        events
    }

    /// Agents a bot can run on (index 0 is "follow the app default").
    pub fn bots_agent_choices(&self) -> Vec<AgentChoice> {
        self.providers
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
        self.bots
            .selected_bot()
            .and_then(|bot| MemoryFiles::new(&self.bots.store.home_dir(bot)).load().ok())
            .map(|memory| memory.facts().to_vec())
            .unwrap_or_default()
    }

    /// The memory history of the open bot, newest first.
    pub fn bots_memory_history(&self) -> Vec<HistoryEntry> {
        let mut history = self
            .bots
            .selected_bot()
            .map(|bot| MemoryFiles::new(&self.bots.store.home_dir(bot)).history())
            .unwrap_or_default();
        history.reverse();
        history.truncate(8);
        history
    }

    /// Lines, words and a one-line description of the open bot's soul, and whether it is still
    /// the starter text.
    pub fn bots_soul_summary(&self) -> Option<(usize, usize, String, bool)> {
        let bot = self.bots.selected_bot()?;
        let text = lumen_bots::home::read_text(
            &self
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
        let query = self.settings_ui.text(SettingsField::BotTemplateSearch);
        templates::filter(query, self.bots.templates.category)
    }

    /// The dialog state.
    pub fn bots_templates(&self) -> &TemplatesUi {
        &self.bots.templates
    }

    // ---- global preferences ---------------------------------------------------------------

    pub fn bots_set_enabled(&mut self, on: bool) {
        self.bots.prefs.enabled = on;
        self.bots.save_prefs();
        self.bots.sync();
    }

    pub fn bots_set_confirm_agent_switch(&mut self, on: bool) {
        self.bots.prefs.confirm_agent_switch = on;
        self.bots.save_prefs();
    }

    pub fn bots_set_queue_followups(&mut self, on: bool) {
        self.bots.prefs.queue_followups = on;
        self.bots.save_prefs();
    }

    pub fn bots_set_cleanup_finished(&mut self, on: bool) {
        self.bots.prefs.cleanup_finished = on;
        self.bots.save_prefs();
    }

    // ---- creating, opening, removing -----------------------------------------------------

    /// Open the Bots pane on one bot's page (`None` = the list).
    pub fn bots_open(&mut self, id: Option<&str>) {
        self.bots.selected = id
            .filter(|id| self.bots.bots.iter().any(|bot| bot.id == *id))
            .map(str::to_owned);
        self.bots.connector_open = None;
        self.show_settings_pane(SettingsPane::Bots);
        self.bots_load_fields();
    }

    /// Fill the page's text fields from the open bot.
    fn bots_load_fields(&mut self) {
        let Some(bot) = self.bots.selected_bot().cloned() else {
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
    }

    /// Create a bot (`template_id` empty = blank), open its page and return its id.
    pub fn bots_create(&mut self, template_id: &str) -> Option<String> {
        let template = templates::find(template_id);
        let now = lumen_core::timeutil::now_secs();
        let mut list = std::mem::take(&mut self.bots.bots);
        let created = self.bots.store.create(&mut list, "", template, now);
        self.bots.bots = list;
        match created {
            Ok(bot) => {
                self.bots.templates.open = false;
                self.bots.sync();
                self.bots_open(Some(&bot.id));
                Some(bot.id)
            }
            Err(err) => {
                self.workflow_note(
                    &format!("Cannot create the bot: {err}"),
                    &format!("봇을 만들 수 없습니다: {err}"),
                );
                None
            }
        }
    }

    /// Delete the open bot (two presses) and its home folder.
    pub fn bots_delete_selected(&mut self) {
        let Some(id) = self.bots.selected.clone() else {
            return;
        };
        if !self.settings_confirm(Confirm::BotRemove(id.clone())) {
            return;
        }
        let mut list = std::mem::take(&mut self.bots.bots);
        let result = self.bots.store.remove(&mut list, &id, true);
        self.bots.bots = list;
        if let Err(err) = result {
            self.workflow_note(
                &format!("Cannot delete the bot: {err}"),
                &format!("봇을 삭제할 수 없습니다: {err}"),
            );
        }
        self.bots.selected = None;
        self.bots.sync();
    }

    // ---- the open bot ----------------------------------------------------------------------

    fn bots_edit(&mut self, change: impl FnOnce(&mut Bot)) {
        if let Some(bot) = self.bots.bot_mut() {
            change(bot);
            self.bots.save_bots();
            self.bots.sync();
        }
    }

    pub fn bots_set_paused(&mut self, paused: bool) {
        self.bots_edit(|bot| bot.paused = paused);
    }

    pub fn bots_set_notifications(&mut self, on: bool) {
        self.bots_edit(|bot| bot.notifications = on);
    }

    /// Save the name field; an empty or duplicate name is made unique.
    pub fn bots_commit_name(&mut self) {
        let typed = self.settings_ui.text(SettingsField::BotName).to_owned();
        let clean = lumen_bots::model::clean_name(&typed);
        if clean.is_empty() {
            return;
        }
        let taken: Vec<String> = self
            .bots
            .bots
            .iter()
            .filter(|b| Some(&b.id) != self.bots.selected.as_ref())
            .map(|b| b.name.clone())
            .collect();
        let name = lumen_bots::model::free_name(&clean, &taken);
        self.bots_edit(|bot| bot.name = name);
    }

    pub fn bots_commit_instructions(&mut self) {
        let text = self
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
        self.bots.connector_open
    }

    pub fn bots_set_mode(&mut self, mode: BotMode) {
        self.bots_edit(|bot| bot.agent.mode = mode);
    }

    /// Scope: 0 = home folder, 1 = a project folder, 2 = a git worktree of a repository.
    pub fn bots_set_scope(&mut self, kind: u8) {
        let path = self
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

    /// Open the soul or memory file in the editor.
    pub fn bots_open_file(&mut self, file: &str) {
        let Some(bot) = self.bots.selected_bot() else {
            return;
        };
        let path = self.bots.store.home_dir(bot).join(file);
        self.open_file(&path.to_string_lossy());
    }

    // ---- memory ----------------------------------------------------------------------------

    fn bots_memory_op<T>(
        &mut self,
        op: impl FnOnce(&MemoryFiles<'_>, u64) -> Result<T, lumen_bots::home::HomeError>,
    ) -> Option<T> {
        let bot = self.bots.selected_bot()?;
        let dir = self.bots.store.home_dir(bot);
        let files = MemoryFiles::new(&dir);
        op(&files, lumen_core::timeutil::now_secs()).ok()
    }

    pub fn bots_memory_add(&mut self) {
        let text = self
            .settings_ui
            .text(SettingsField::BotMemoryAdd)
            .to_owned();
        if let Some(Err(refusal)) = self.bots_memory_op(|files, now| files.add(&text, "you", now)) {
            self.workflow_note(
                &format!("Not saved: {refusal}"),
                &format!("저장하지 않았습니다: {refusal}"),
            );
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
            self.workflow_note(
                &format!("Removed {removed} duplicate facts"),
                &format!("중복된 기억 {removed}개를 지웠습니다"),
            );
        }
    }

    // ---- connectors ------------------------------------------------------------------------

    /// Open or close the setup form of a connector; opening fills the allow-list fields.
    pub fn bots_toggle_connector_form(&mut self, kind: ConnectorKind) {
        if self.bots.connector_open == Some(kind) {
            self.bots.connector_open = None;
            return;
        }
        self.bots.connector_open = Some(kind);
        let config = self
            .bots
            .selected_bot()
            .and_then(|bot| bot.connector(kind).cloned())
            .unwrap_or_else(|| ConnectorConfig::new(kind));
        self.settings_set_text(SettingsField::BotChats, &config.allowed_chats.join(", "));
        self.settings_set_text(SettingsField::BotUsers, &config.allowed_users.join(", "));
        self.settings_set_text(SettingsField::BotTokenA, "");
        self.settings_set_text(SettingsField::BotTokenB, "");
    }

    /// Save the connector form: new tokens go to the secret store, the allow-lists to the bot.
    pub fn bots_save_connector(&mut self, kind: ConnectorKind) {
        let Some(bot_id) = self.bots.selected.clone() else {
            return;
        };
        for (field_id, (name, _)) in [SettingsField::BotTokenA, SettingsField::BotTokenB]
            .into_iter()
            .zip(kind.secret_fields())
        {
            let value = self.settings_ui.text(field_id).trim().to_owned();
            if !value.is_empty() {
                let _ = self.bots.secrets.put(
                    secrets::SERVICE,
                    &secrets::account(&bot_id, kind.slug(), name),
                    &value,
                );
                self.settings_set_text(field_id, "");
            }
        }
        let chats = split_list(self.settings_ui.text(SettingsField::BotChats));
        let users = split_list(self.settings_ui.text(SettingsField::BotUsers));
        self.bots_edit(|bot| {
            let config = bot.ensure_connector(kind);
            config.enabled = true;
            config.allowed_chats = chats;
            config.allowed_users = users;
        });
        self.bots.manager.restart(&bot_id);
        self.bots.sync();
    }

    /// Point a connector at another API base (a self-hosted gateway). Only `https`, or `http` on
    /// this computer, is accepted. An empty text restores the real service.
    pub fn bots_set_connector_endpoint(&mut self, kind: ConnectorKind, url: &str) -> bool {
        let url = url.trim().trim_end_matches('/').to_owned();
        if !url.is_empty() && lumen_bots::connector::validate_endpoint(&url).is_err() {
            self.workflow_note(
                "An endpoint must be https, or http on this computer",
                "엔드포인트는 https이거나 이 컴퓨터의 http여야 합니다",
            );
            return false;
        }
        self.bots_edit(|bot| bot.ensure_connector(kind).endpoint = url);
        true
    }

    /// Remove a connector and its saved tokens.
    pub fn bots_remove_connector(&mut self, kind: ConnectorKind) {
        let Some(bot_id) = self.bots.selected.clone() else {
            return;
        };
        for (name, _) in kind.secret_fields() {
            let _ = self.bots.secrets.delete(
                secrets::SERVICE,
                &secrets::account(&bot_id, kind.slug(), name),
            );
        }
        self.bots_edit(|bot| bot.connectors.retain(|c| c.kind != kind));
        self.bots.connector_open = None;
    }

    /// Turn a connector on or off without losing its tokens.
    pub fn bots_set_connector_enabled(&mut self, kind: ConnectorKind, on: bool) {
        self.bots_edit(|bot| bot.ensure_connector(kind).enabled = on);
    }

    /// Allow the person behind an access request.
    pub fn bots_allow_request(&mut self, request: &AccessRequest) {
        let (kind, user, bot_id) = (
            request.connector,
            request.user.clone(),
            request.bot_id.clone(),
        );
        if let Some(bot) = self.bots.bots.iter_mut().find(|bot| bot.id == bot_id) {
            let config = bot.ensure_connector(kind);
            if !config.allowed_users.contains(&user) {
                config.allowed_users.push(user.clone());
            }
        }
        self.bots.hub.resolve_access(&bot_id, kind, &user);
        self.bots.save_bots();
        self.bots.manager.restart(&bot_id);
        self.bots.sync();
    }

    // ---- schedules -------------------------------------------------------------------------

    /// Add a schedule from the cron and prompt fields (created turned off).
    pub fn bots_add_schedule(&mut self) {
        let cron = self
            .settings_ui
            .text(SettingsField::BotCron)
            .trim()
            .to_owned();
        let prompt = self
            .settings_ui
            .text(SettingsField::BotPrompt)
            .trim()
            .to_owned();
        if prompt.is_empty() || lumen_workspace::automations::next_run_after(&cron, 0).is_none() {
            self.workflow_note(
                "Enter a prompt and a valid schedule such as 0 9 * * 1-5",
                "프롬프트와 0 9 * * 1-5 같은 올바른 일정을 입력하세요",
            );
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
        self.bots_edit(|bot| bot.schedules.retain(|s| s.id != id));
    }

    /// Run a schedule's prompt now ("Look now").
    pub fn bots_run_schedule_now(&mut self, id: &str) {
        let Some(bot) = self.bots.selected_bot().cloned() else {
            return;
        };
        if let Some(item) = bot.schedules.iter().find(|s| s.id == id) {
            self.bots
                .manager
                .run_now(&bot, &item.id, &item.label, &item.prompt);
        }
    }

    // ---- templates dialog ------------------------------------------------------------------

    pub fn bots_open_templates(&mut self) {
        self.bots.templates = TemplatesUi {
            open: true,
            category: None,
            selected: templates::TEMPLATES.first().map(|t| t.id),
            scroll: 0.0,
        };
        self.settings_set_text(SettingsField::BotTemplateSearch, "");
        self.settings_focus_field(SettingsField::BotTemplateSearch);
    }

    pub fn bots_close_templates(&mut self) {
        self.bots.templates.open = false;
        self.settings_blur();
    }

    pub fn bots_set_template_category(&mut self, category: Option<Category>) {
        self.bots.templates.category = category;
        self.bots.templates.scroll = 0.0;
    }

    pub fn bots_select_template(&mut self, id: &'static str) {
        self.bots.templates.selected = Some(id);
    }

    /// Create a bot from the highlighted template.
    pub fn bots_use_selected_template(&mut self) {
        if let Some(id) = self.bots.templates.selected {
            self.bots_create(id);
        }
    }

    /// "From a link": bot packages arrive as files, so point the user at the import path.
    pub fn bots_link_hint(&mut self) {
        self.workflow_note(
            "Bot packages are shared as files. Copy the package folder into the bots folder and restart bots.",
            "봇 패키지는 파일로 공유됩니다. 패키지 폴더를 봇 폴더에 복사한 뒤 봇을 다시 시작하세요.",
        );
    }

    /// Wheel over the templates dialog: scroll its list and keep the event from the page behind.
    pub(crate) fn bots_templates_wheel(&mut self, delta: f32) -> bool {
        if !self.bots.templates.open {
            return false;
        }
        self.bots.templates.scroll = (self.bots.templates.scroll - delta).clamp(0.0, 4_000.0);
        true
    }

    /// Keys while the templates dialog is open: Escape closes it; the search field keeps the rest.
    pub(crate) fn bots_templates_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        if !self.bots.templates.open {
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
                let kind = match self.bots.selected_bot().map(|bot| &bot.scope) {
                    Some(BotScope::Project { .. }) => 1,
                    Some(BotScope::Worktree { .. }) => 2,
                    _ => 0,
                };
                self.bots_set_scope(kind);
            }
            SettingsField::BotCron | SettingsField::BotPrompt => self.bots_add_schedule(),
            SettingsField::BotChats
            | SettingsField::BotUsers
            | SettingsField::BotTokenA
            | SettingsField::BotTokenB => {
                if let Some(kind) = self.bots.connector_open {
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
        if self.bots.bots.is_empty() {
            return false;
        }
        if self.bots.last_poll.is_some_and(|at| at.elapsed() < POLL) {
            return false;
        }
        self.bots.last_poll = Some(Instant::now());
        if self.bots.prefs.enabled
            && self
                .bots
                .manager
                .tick(&mut self.bots.bots, lumen_core::timeutil::now_secs())
        {
            self.bots.save_bots();
        }
        let mut fingerprint = String::new();
        for bot in &self.bots.bots {
            fingerprint.push_str(&format!(
                "{}:{:?}:{}:{};",
                bot.id,
                self.bots.manager.statuses(&bot.id),
                self.bots.hub.events(Some(&bot.id)).len(),
                self.bots.hub.access_requests(&bot.id).len()
            ));
        }
        let changed = fingerprint != self.bots.fingerprint;
        self.bots.fingerprint = fingerprint;
        changed
    }
}

// ---- scenes ------------------------------------------------------------------------------------

impl State {
    /// Two fixed bots, held in memory only, so scenes render the same on every run.
    fn scene_bots_seed(&mut self) {
        self.bots.prefs.enabled = true;
        self.bots.scene = true;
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
        self.bots.bots = vec![cos, review];
    }

    /// `list`, `page` and `templates`: the Bots pane, one bot's page and the templates dialog.
    pub(crate) fn scene_bots(&mut self, kind: &str) {
        self.scene_bots_seed();
        match kind {
            "page" => {
                self.bots.selected = Some("bot_scene_cos".to_owned());
                self.bots.connector_open = Some(ConnectorKind::Telegram);
                self.show_settings_pane(SettingsPane::Bots);
                self.settings_set_text(SettingsField::BotName, "CoS");
            }
            "templates" => {
                self.home();
                self.bots_open_templates();
                self.settings_blur();
            }
            "sidebar" => self.home(),
            _ => self.show_settings_pane(SettingsPane::Bots),
        }
    }
}
