//! Creating, editing and configuring one bot.

use super::*;

impl State {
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
    pub(super) fn bots_load_fields(&mut self) {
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
                self.settings_note(lumen_i18n::tr_with(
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
            self.settings_note(lumen_i18n::tr_with(
                "korean.msg.cannot_delete_the_bot",
                &[("err", &err)],
            ));
        }
        self.automation.bots.selected = None;
        self.automation.bots.sync();
    }

    // ---- the open bot ----------------------------------------------------------------------

    pub(super) fn bots_edit(&mut self, change: impl FnOnce(&mut Bot)) {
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
                self.settings_note(lumen_i18n::tr_with(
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
                self.settings_note(lumen_i18n::tr_with(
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
                self.settings_note(lumen_i18n::tr_with(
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
}
