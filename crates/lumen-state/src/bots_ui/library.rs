//! Memory, work items, templates, import and sharing.

use super::*;

impl State {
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
            self.settings_note(lumen_i18n::tr(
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
                    lumen_i18n::tr_with(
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
                    self.settings_note(lumen_i18n::tr_with(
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
                self.settings_note(lumen_i18n::tr_with(
                    "korean.msg.cannot_create_the_bot",
                    &[("err", &err)],
                ));
                None
            }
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
        self.settings_note(lumen_i18n::tr("korean.msg.bot_sharing_is_on"));
    }

    /// Stop sharing the selected bot.
    pub fn bots_stop_share(&mut self) {
        self.automation.bots.share_active = false;
        self.automation.bots.share_copied = false;
        self.settings_note(lumen_i18n::tr("korean.msg.sharing_stopped"));
    }

    /// Copy the selected bot share link to the clipboard.
    pub fn bots_copy_share_link(&mut self) {
        let link = self.bots_share_link();
        let copied = self.clipboard_set(&link);
        self.automation.bots.share_copied = copied;
        if copied {
            self.settings_note(lumen_i18n::tr("korean.msg.share_link_copied"));
        } else {
            self.settings_note(lumen_i18n::tr("korean.msg.could_not_copy_the_link"));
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

    // ---- memory ----------------------------------------------------------------------------

    pub(super) fn bots_memory_op<T>(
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
            self.settings_note(lumen_i18n::tr_with(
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
            self.settings_note(lumen_i18n::tr_with(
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
        self.settings_note(lumen_i18n::tr("bots.tidying_memory_with_the_model"));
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
            Err(problem) => self.settings_note(lumen_i18n::tr_with(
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
                        self.settings_note(lumen_i18n::tr_with(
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
                self.settings_note(lumen_i18n::tr_with(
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
        self.settings_note(lumen_i18n::tr(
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
}
