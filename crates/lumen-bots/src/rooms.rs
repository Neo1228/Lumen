//! Group rooms: named chats where several bots share a conversation. A room records which bot
//! members are in it and whether group chatter must mention a bot to wake it.

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ids::new_id;
use crate::model::{Bot, ConnectorKind};

/// File in the bots directory.
pub const ROOMS_FILE: &str = "rooms.json";
/// Most rooms kept.
pub const ROOMS_CAP: usize = 64;
/// Most bots one room holds.
pub const ROOM_MEMBERS_CAP: usize = 32;

/// One group room.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupRoom {
    pub id: String,
    pub name: String,
    pub connector: ConnectorKind,
    /// Chat or channel id used by the connector.
    pub chat: String,
    /// Bot ids that listen in this room.
    pub bots: Vec<String>,
    /// Only answer messages that mention or reply to the bot.
    pub mention_only: bool,
    pub created_at: u64,
}

impl GroupRoom {
    /// Validate fields before saving.
    ///
    /// # Errors
    /// The reason the room is not valid.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("a room needs a name".to_owned());
        }
        if self.chat.trim().is_empty() {
            return Err("a room needs a chat id".to_owned());
        }
        if self.bots.is_empty() {
            return Err("pick at least one bot for the room".to_owned());
        }
        if self.bots.len() > ROOM_MEMBERS_CAP {
            return Err("too many bots in one room".to_owned());
        }
        Ok(())
    }
}

/// Rooms stored in `<data>/bots/rooms.json`.
#[derive(Clone, Debug)]
pub struct RoomStore {
    root: PathBuf,
}

impl RoomStore {
    /// A store rooted at the bots directory.
    #[must_use]
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Load rooms; a missing or unreadable file is empty.
    #[must_use]
    pub fn load(&self) -> Vec<GroupRoom> {
        std::fs::read_to_string(self.root.join(ROOMS_FILE))
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<GroupRoom>>(&text).ok())
            .map(|rooms| rooms.into_iter().take(ROOMS_CAP).collect())
            .unwrap_or_default()
    }

    /// Save rooms atomically, owner-only.
    ///
    /// # Errors
    /// Fails when the folder or file cannot be written.
    pub fn save(&self, rooms: &[GroupRoom]) -> io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        let text = serde_json::to_string_pretty(rooms).map_err(io::Error::other)?;
        lumen_core::fsutil::write_private(&self.root.join(ROOMS_FILE), text)
    }

    /// Add a room after checking it and that every member bot exists.
    ///
    /// # Errors
    /// The reason the room was refused or an I/O failure.
    pub fn add(
        &self,
        rooms: &mut Vec<GroupRoom>,
        mut room: GroupRoom,
        bots: &[Bot],
    ) -> Result<GroupRoom, String> {
        room.name = room.name.trim().chars().take(64).collect();
        room.chat = room.chat.trim().chars().take(128).collect();
        room.bots.retain(|id| bots.iter().any(|bot| bot.id == *id));
        room.bots.dedup();
        room.validate()?;
        if rooms.len() >= ROOMS_CAP {
            return Err("too many rooms".to_owned());
        }
        if rooms
            .iter()
            .any(|other| other.connector == room.connector && other.chat == room.chat)
        {
            return Err("a room already covers this chat".to_owned());
        }
        if room.id.is_empty() {
            room.id = new_id("room");
        }
        rooms.push(room.clone());
        self.save(rooms).map_err(|err| err.to_string())?;
        Ok(room)
    }

    /// Remove room `id`; true when it existed.
    ///
    /// # Errors
    /// Fails when the file cannot be written.
    pub fn remove(&self, rooms: &mut Vec<GroupRoom>, id: &str) -> Result<bool, String> {
        let before = rooms.len();
        rooms.retain(|room| room.id != id);
        if rooms.len() == before {
            return Ok(false);
        }
        self.save(rooms).map_err(|err| err.to_string())?;
        Ok(true)
    }
}

/// Apply rooms to a copy of `bots`: every member bot gets the room's chat allowed on the room's
/// connector (created enabled when missing) and follows the room's mention rule.
#[must_use]
pub fn apply_rooms(bots: &[Bot], rooms: &[GroupRoom]) -> Vec<Bot> {
    let mut effective = bots.to_vec();
    for room in rooms {
        for bot in &mut effective {
            if !room.bots.iter().any(|id| id == &bot.id) {
                continue;
            }
            let config = bot.ensure_connector(room.connector);
            if !config.allowed_chats.contains(&room.chat) {
                config.allowed_chats.push(room.chat.clone());
            }
            config.mention_only = room.mention_only;
        }
    }
    effective
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ConnectorConfig;
    use crate::store::BotStore;
    use lumen_core::testutil::TestDir;

    fn bot(id: &str, folder: &str) -> Bot {
        Bot {
            id: id.into(),
            name: id.into(),
            folder: folder.into(),
            ..Bot::default()
        }
    }

    #[test]
    fn rooms_validate_members_and_save() {
        let dir = TestDir::new("bot-rooms");
        let store = RoomStore::new(dir.join("bots"));
        let bots = vec![bot("a", "a"), bot("b", "b")];
        let mut rooms = Vec::new();
        let room = GroupRoom {
            name: "Ops".into(),
            connector: ConnectorKind::Telegram,
            chat: "-100".into(),
            bots: vec!["a".into(), "ghost".into()],
            mention_only: true,
            ..GroupRoom::default()
        };
        let saved = store.add(&mut rooms, room.clone(), &bots).expect("add");
        assert_eq!(saved.bots, vec!["a".to_owned()]);
        assert!(store.add(&mut rooms, room, &bots).is_err());
        let loaded = store.load();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, saved.id);
        assert!(store.remove(&mut rooms, &saved.id).expect("remove"));
        assert!(store.load().is_empty());
    }

    #[test]
    fn applying_rooms_allows_the_chat_and_sets_mention_gating() {
        let bots = vec![bot("a", "a"), bot("b", "b")];
        let rooms = vec![GroupRoom {
            name: "Ops".into(),
            connector: ConnectorKind::Slack,
            chat: "C9".into(),
            bots: vec!["a".into()],
            mention_only: false,
            ..GroupRoom::default()
        }];
        let effective = apply_rooms(&bots, &rooms);
        let config = effective[0]
            .connector(ConnectorKind::Slack)
            .expect("connector");
        assert_eq!(config.allowed_chats, vec!["C9".to_owned()]);
        assert!(!config.mention_only);
        assert!(effective[1].connector(ConnectorKind::Slack).is_none());
        // The input bots are untouched.
        assert!(bots[0].connectors.is_empty());
        let base = Bot {
            connectors: vec![ConnectorConfig {
                allowed_chats: vec!["C1".into()],
                ..ConnectorConfig::new(ConnectorKind::Slack)
            }],
            ..bot("a", "a")
        };
        let applied = apply_rooms(&[base], &rooms);
        assert_eq!(
            applied[0]
                .connector(ConnectorKind::Slack)
                .expect("c")
                .allowed_chats,
            vec!["C1".to_owned(), "C9".to_owned()]
        );
    }

    #[test]
    fn store_create_does_not_need_rooms() {
        let dir = TestDir::new("bot-rooms-store");
        let store = BotStore::new(dir.join("bots"));
        let mut list = Vec::new();
        store.create(&mut list, "A", None, 1).expect("create");
        assert!(RoomStore::new(store.root().to_path_buf()).load().is_empty());
    }

    #[test]
    fn room_needs_name_chat_and_members() {
        let room = GroupRoom {
            name: String::new(),
            ..GroupRoom::default()
        };
        assert!(room.validate().is_err());
        let room = GroupRoom {
            name: "x".into(),
            chat: String::new(),
            bots: vec!["a".into()],
            ..GroupRoom::default()
        };
        assert!(room.validate().is_err());
    }
}
