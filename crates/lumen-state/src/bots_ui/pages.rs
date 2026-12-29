//! Subpages of one bot's page: who can ask, the members of a group room and the item pane.
//! Everything here edits data the bot model and its stores already keep.

use super::*;
use lumen_bots::items::ItemStatus;

/// Which part of the open bot's page is showing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum BotPage {
    /// The bot's first screen and settings.
    #[default]
    Overview,
    /// Who may ask this bot through one connector.
    WhoCanAsk(ConnectorKind),
    /// The members of one group room (room id).
    Members(String),
}

impl State {
    /// The subpage of the open bot that is showing.
    pub fn bots_page(&self) -> &BotPage {
        &self.automation.bots.page
    }

    /// Show a subpage of the open bot. Entering "who can ask" clears its two add fields.
    pub fn bots_go(&mut self, page: BotPage) {
        if matches!(page, BotPage::WhoCanAsk(_)) {
            self.settings_set_text(SettingsField::BotChats, "");
            self.settings_set_text(SettingsField::BotUsers, "");
        }
        self.automation.bots.connector_open = None;
        self.automation.bots.page = page;
    }

    // ---- who can ask -----------------------------------------------------------------------

    fn bots_edit_connector(
        &mut self,
        kind: ConnectorKind,
        change: impl FnOnce(&mut ConnectorConfig),
    ) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        let mut changed = false;
        self.bots_edit(|bot| {
            if let Some(config) = bot.connectors.iter_mut().find(|c| c.kind == kind) {
                change(config);
                changed = true;
            }
        });
        if changed {
            self.automation.bots.restart_host(&bot_id);
        }
    }

    /// Allow the people typed in the add field, from any chat.
    pub fn bots_allow_people(&mut self, kind: ConnectorKind) {
        let added = split_list(self.app.settings_ui.text(SettingsField::BotUsers));
        if added.is_empty() {
            return;
        }
        self.bots_edit_connector(kind, |config| {
            for user in added {
                if !config.allowed_users.contains(&user) {
                    config.allowed_users.push(user);
                }
            }
        });
        self.settings_set_text(SettingsField::BotUsers, "");
    }

    /// Allow every person in the chats typed in the add field.
    pub fn bots_allow_chats(&mut self, kind: ConnectorKind) {
        let added = split_list(self.app.settings_ui.text(SettingsField::BotChats));
        if added.is_empty() {
            return;
        }
        self.bots_edit_connector(kind, |config| {
            for chat in added {
                if !config.allowed_chats.contains(&chat) {
                    config.allowed_chats.push(chat);
                }
            }
        });
        self.settings_set_text(SettingsField::BotChats, "");
    }

    /// Stop answering one person.
    pub fn bots_revoke_person(&mut self, kind: ConnectorKind, user: &str) {
        self.bots_edit_connector(kind, |config| config.allowed_users.retain(|id| id != user));
    }

    /// Stop answering one chat.
    pub fn bots_revoke_chat(&mut self, kind: ConnectorKind, chat: &str) {
        self.bots_edit_connector(kind, |config| config.allowed_chats.retain(|id| id != chat));
    }

    /// In group chats, answer only messages that mention the bot or reply to it.
    pub fn bots_set_connector_mention_only(&mut self, kind: ConnectorKind, on: bool) {
        self.bots_edit_connector(kind, |config| config.mention_only = on);
    }

    // ---- group room members ----------------------------------------------------------------

    /// One room by id.
    pub fn bots_room(&self, id: &str) -> Option<GroupRoom> {
        self.automation
            .bots
            .rooms
            .iter()
            .find(|room| room.id == id)
            .cloned()
    }

    pub(super) fn bots_edit_room(&mut self, id: &str, change: impl FnOnce(&mut GroupRoom)) -> bool {
        let mut rooms = self.automation.bots.rooms.clone();
        let Some(room) = rooms.iter_mut().find(|room| room.id == id) else {
            return false;
        };
        change(room);
        if self.automation.bots.room_store.save(&rooms).is_err() {
            self.settings_note(crate::i18n::tr("korean.msg.cannot_save_the_room"));
            return false;
        }
        self.automation.bots.rooms = rooms;
        self.automation.bots.sync();
        true
    }

    /// Put another bot into a room.
    pub fn bots_room_add_member(&mut self, room_id: &str, bot_id: &str) {
        let known = self.automation.bots.bots.iter().any(|bot| bot.id == bot_id);
        let full = self
            .bots_room(room_id)
            .is_none_or(|room| room.bots.len() >= lumen_bots::rooms::ROOM_MEMBERS_CAP);
        if !known || full {
            return;
        }
        let id = bot_id.to_owned();
        self.bots_edit_room(room_id, |room| {
            if !room.bots.contains(&id) {
                room.bots.push(id);
            }
        });
    }

    /// Take a bot out of a room. The last member cannot leave this way; the room goes instead.
    pub fn bots_room_remove_member(&mut self, room_id: &str, bot_id: &str) {
        let Some(room) = self.bots_room(room_id) else {
            return;
        };
        if room.bots.len() <= 1 {
            self.bots_remove_room(room_id);
            return;
        }
        let id = bot_id.to_owned();
        self.bots_edit_room(room_id, |room| room.bots.retain(|member| *member != id));
    }

    /// Whether members answer only messages that mention or reply to them.
    pub fn bots_room_set_mention_only(&mut self, room_id: &str, on: bool) {
        self.bots_edit_room(room_id, |room| room.mention_only = on);
    }

    // ---- the item pane ---------------------------------------------------------------------

    /// Open an item in the pane (or close the pane with `None`) and load its edit fields.
    pub fn bots_select_item(&mut self, id: Option<&str>) {
        let item = id.and_then(|id| self.bots_items().into_iter().find(|item| item.id == id));
        self.automation.bots.selected_item = item.as_ref().map(|item| item.id.clone());
        let (title, detail) = item
            .map(|item| (item.title, item.detail))
            .unwrap_or_default();
        self.settings_set_text(SettingsField::BotItemTitle, &title);
        self.settings_set_text(SettingsField::BotItemDetail, &detail);
        self.settings_set_text(SettingsField::BotItemComment, "");
        self.settings_set_text(SettingsField::BotItemLink, "");
        let due = self
            .bots_open_item()
            .filter(|item| item.due > 0)
            .map(|item| lumen_bots::items::day_text(item.due))
            .unwrap_or_default();
        self.settings_set_text(SettingsField::BotItemDue, &due);
    }

    /// The item the pane shows.
    pub fn bots_open_item(&self) -> Option<Item> {
        let id = self.bots_selected_item()?;
        self.bots_items().into_iter().find(|item| item.id == id)
    }

    /// Whether the pane's title or note differ from what is saved.
    pub fn bots_item_dirty(&self) -> bool {
        self.bots_open_item().is_some_and(|item| {
            self.app.settings_ui.text(SettingsField::BotItemTitle) != item.title
                || self.app.settings_ui.text(SettingsField::BotItemDetail) != item.detail
        })
    }

    /// Save the pane's title and note.
    pub fn bots_save_item(&mut self) {
        let (Some(bot), Some(id)) = (
            self.automation.bots.selected_bot().cloned(),
            self.bots_selected_item(),
        ) else {
            return;
        };
        let title = self
            .app
            .settings_ui
            .text(SettingsField::BotItemTitle)
            .to_owned();
        let detail = self
            .app
            .settings_ui
            .text(SettingsField::BotItemDetail)
            .to_owned();
        let home = self.automation.bots.store.home_dir(&bot);
        let board = ItemsBoard::new(&home);
        match board.edit(&id, &title, &detail, lumen_core::timeutil::now_secs()) {
            Ok(true) => {
                self.automation.bots.hub.note(
                    &bot.id,
                    lumen_bots::EventKind::Item,
                    format!("edited: {}", title.trim()),
                );
                self.bots_select_item(Some(&id));
            }
            Ok(false) => {}
            Err(problem) => self.settings_note(crate::i18n::tr_with(
                "korean.msg.cannot_save_the_item",
                &[("problem", &problem)],
            )),
        }
    }

    fn bots_item_change(
        &mut self,
        note: &str,
        change: impl FnOnce(&ItemsBoard<'_>, &str, u64) -> Result<bool, String>,
    ) -> bool {
        let note = &crate::i18n::tr_source(note);
        let (Some(bot), Some(id)) = (
            self.automation.bots.selected_bot().cloned(),
            self.bots_selected_item(),
        ) else {
            return false;
        };
        let home = self.automation.bots.store.home_dir(&bot);
        let board = ItemsBoard::new(&home);
        match change(&board, &id, lumen_core::timeutil::now_secs()) {
            Ok(true) => {
                let title = self
                    .bots_open_item()
                    .map(|item| item.title)
                    .unwrap_or_default();
                self.automation.bots.hub.note(
                    &bot.id,
                    lumen_bots::EventKind::Item,
                    format!("{note}: {title}"),
                );
                true
            }
            Ok(false) => false,
            Err(problem) => {
                self.settings_note(crate::i18n::tr_with(
                    "korean.msg.cannot_change_the_item",
                    &[("problem", &problem)],
                ));
                false
            }
        }
    }

    /// Add the pane's comment field as a comment from the owner.
    pub fn bots_add_item_comment(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(SettingsField::BotItemComment)
            .to_owned();
        if self.bots_item_change("commented", |board, id, now| {
            board.add_comment(id, "you", &text, now)
        }) {
            self.settings_set_text(SettingsField::BotItemComment, "");
        }
    }

    /// Add the pane's link field as a link.
    pub fn bots_add_item_link(&mut self) {
        let link = self
            .app
            .settings_ui
            .text(SettingsField::BotItemLink)
            .to_owned();
        if self.bots_item_change("linked", |board, id, now| board.add_link(id, &link, now)) {
            self.settings_set_text(SettingsField::BotItemLink, "");
        }
    }

    pub fn bots_remove_item_link(&mut self, link: &str) {
        self.bots_item_change("unlinked", |board, id, now| {
            board.remove_link(id, link, now)
        });
    }

    /// Set the due day from the pane's field (`YYYY-MM-DD`; empty clears it).
    pub fn bots_set_item_due(&mut self) {
        let day = self
            .app
            .settings_ui
            .text(SettingsField::BotItemDue)
            .to_owned();
        self.bots_item_change("due date set", |board, id, now| {
            board.set_due(id, &day, now)
        });
    }

    /// Who an item can go to: nobody, the owner, then every bot.
    pub fn bots_assignee_choices(&self) -> Vec<String> {
        std::iter::once(String::new())
            .chain(std::iter::once("you".to_owned()))
            .chain(self.automation.bots.bots.iter().map(|bot| bot.name.clone()))
            .collect()
    }

    /// Hand the open item to `assignee` (empty = nobody).
    pub fn bots_set_item_assignee(&mut self, assignee: &str) {
        self.bots_item_change("assigned", |board, id, now| {
            board.set_assignee(id, assignee, now)
        });
    }

    /// What the bot's activity log says about one item, newest first.
    pub fn bots_item_events(&self, item: &Item) -> Vec<BotEvent> {
        let Some(bot) = self.automation.bots.selected_bot() else {
            return Vec::new();
        };
        let mut events: Vec<BotEvent> = self
            .automation
            .bots
            .hub
            .events(Some(&bot.id))
            .into_iter()
            .filter(|event| {
                event.kind == lumen_bots::EventKind::Item && event.text.contains(&item.title)
            })
            .collect();
        events.reverse();
        events.truncate(8);
        events
    }

    /// Items per status for the open bot, in board order.
    pub fn bots_item_counts(&self) -> Vec<(ItemStatus, usize)> {
        let items = self.bots_items();
        ItemStatus::ALL
            .into_iter()
            .map(|status| (status, items.iter().filter(|i| i.status == status).count()))
            .collect()
    }
}
