//! Group rooms.

use super::*;

impl State {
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
            Err(problem) => self.settings_note(lumen_i18n::tr_with(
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
}
