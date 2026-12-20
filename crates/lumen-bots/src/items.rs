//! The items board: one list of work items per bot, stored in its home folder
//! (`items.json`). Each item has a status the owner and the bot move between columns.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ids::new_id;

/// File under the bot's home folder.
pub const ITEMS_FILE: &str = "items.json";
/// Most items one bot keeps.
pub const ITEMS_CAP: usize = 200;
/// Longest item title, in characters.
pub const TITLE_MAX: usize = 160;
/// Longest item note, in characters.
pub const DETAIL_MAX: usize = 2_000;

/// Where an item stands on the board.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    #[default]
    Open,
    InProgress,
    Waiting,
    Done,
    Dropped,
}

impl ItemStatus {
    /// Every status in board order.
    pub const ALL: [Self; 5] = [
        Self::Open,
        Self::InProgress,
        Self::Waiting,
        Self::Done,
        Self::Dropped,
    ];

    /// Stored and spoken name.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::InProgress => "in_progress",
            Self::Waiting => "waiting",
            Self::Done => "done",
            Self::Dropped => "dropped",
        }
    }

    /// English label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::InProgress => "In progress",
            Self::Waiting => "Waiting",
            Self::Done => "Done",
            Self::Dropped => "Dropped",
        }
    }

    /// The next status in board order, wrapping to `Open`.
    #[must_use]
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// Whether the item still needs work.
    #[must_use]
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Done | Self::Dropped)
    }
}

/// One work item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub title: String,
    /// Optional longer note.
    pub detail: String,
    pub status: ItemStatus,
    /// Where it came from (a chat, a schedule or the owner).
    pub source: String,
    pub created_at: u64,
    pub updated_at: u64,
}

/// The items board of one bot home folder.
#[derive(Clone, Debug)]
pub struct ItemsBoard<'a> {
    home: &'a Path,
}

impl<'a> ItemsBoard<'a> {
    /// The board kept in `home`.
    #[must_use]
    pub const fn new(home: &'a Path) -> Self {
        Self { home }
    }

    fn path(&self) -> PathBuf {
        self.home.join(ITEMS_FILE)
    }

    /// Load the items; a missing or unreadable file is an empty board so it never blocks the bot.
    #[must_use]
    pub fn load(&self) -> Vec<Item> {
        std::fs::read_to_string(self.path())
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<Item>>(&text).ok())
            .map(|items| items.into_iter().take(ITEMS_CAP).collect())
            .unwrap_or_default()
    }

    /// Save the items atomically, owner-only.
    ///
    /// # Errors
    /// Fails when the file cannot be written.
    pub fn save(&self, items: &[Item]) -> io::Result<()> {
        std::fs::create_dir_all(self.home)?;
        let text = serde_json::to_string_pretty(items).map_err(io::Error::other)?;
        lumen_core::fsutil::write_private(&self.path(), text)
    }

    /// Add an item (trimmed title; empty titles are refused).
    ///
    /// # Errors
    /// Refusals (empty title, full board) and I/O failures.
    pub fn add(&self, title: &str, detail: &str, source: &str, now: u64) -> Result<Item, String> {
        let title = clip(normalize(title), TITLE_MAX);
        if title.is_empty() {
            return Err("an item needs a title".to_owned());
        }
        let mut items = self.load();
        if items.len() >= ITEMS_CAP {
            return Err("the items board is full".to_owned());
        }
        let item = Item {
            id: new_id("itm"),
            title,
            detail: clip(normalize(detail), DETAIL_MAX),
            status: ItemStatus::Open,
            source: clip(normalize(source), 80),
            created_at: now,
            updated_at: now,
        };
        items.push(item.clone());
        self.save(&items).map_err(|err| err.to_string())?;
        Ok(item)
    }

    /// Move item `id` to `status`; returns the item when found and changed.
    ///
    /// # Errors
    /// Fails when the file cannot be written.
    pub fn set_status(
        &self,
        id: &str,
        status: ItemStatus,
        now: u64,
    ) -> Result<Option<Item>, String> {
        let mut items = self.load();
        let Some(item) = items.iter_mut().find(|item| item.id == id) else {
            return Ok(None);
        };
        if item.status == status {
            return Ok(Some(item.clone()));
        }
        item.status = status;
        item.updated_at = now;
        let updated = item.clone();
        self.save(&items).map_err(|err| err.to_string())?;
        Ok(Some(updated))
    }

    /// Replace the title and note of `id`.
    ///
    /// # Errors
    /// Refusals and I/O failures.
    pub fn edit(&self, id: &str, title: &str, detail: &str, now: u64) -> Result<bool, String> {
        let title = clip(normalize(title), TITLE_MAX);
        if title.is_empty() {
            return Err("an item needs a title".to_owned());
        }
        let mut items = self.load();
        let Some(item) = items.iter_mut().find(|item| item.id == id) else {
            return Ok(false);
        };
        item.title = title;
        item.detail = clip(normalize(detail), DETAIL_MAX);
        item.updated_at = now;
        self.save(&items).map_err(|err| err.to_string())?;
        Ok(true)
    }

    /// Remove item `id`; true when it existed.
    ///
    /// # Errors
    /// Fails when the file cannot be written.
    pub fn remove(&self, id: &str) -> Result<bool, String> {
        let mut items = self.load();
        let before = items.len();
        items.retain(|item| item.id != id);
        if items.len() == before {
            return Ok(false);
        }
        self.save(&items).map_err(|err| err.to_string())?;
        Ok(true)
    }

    /// Whether an active item was last updated more than `days` days before `now`.
    #[must_use]
    pub fn is_stale(item: &Item, days: u32, now: u64) -> bool {
        item.status.is_active()
            && days > 0
            && now.saturating_sub(item.updated_at) >= u64::from(days) * 86_400
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(text: String, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    #[test]
    fn items_add_move_edit_remove_and_persist() {
        let dir = TestDir::new("bot-items");
        let board = ItemsBoard::new(&dir);
        let first = board
            .add("Review #412", "read the diff", "chat", 10)
            .expect("add");
        let second = board
            .add("Draft release notes", "", "owner", 11)
            .expect("add");
        assert_eq!(first.status, ItemStatus::Open);
        assert_eq!(board.load().len(), 2);
        let moved = board
            .set_status(&first.id, ItemStatus::Waiting, 20)
            .expect("move")
            .expect("found");
        assert_eq!((moved.status, moved.updated_at), (ItemStatus::Waiting, 20));
        assert!(
            board
                .edit(&second.id, "Draft notes", "for 0.2", 21)
                .expect("edit")
        );
        assert!(board.remove(&first.id).expect("remove"));
        let left = board.load();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].title, "Draft notes");
        assert_eq!(left[0].detail, "for 0.2");
    }

    #[test]
    fn empty_titles_are_refused_and_unreadable_files_are_an_empty_board() {
        let dir = TestDir::new("bot-items-bad");
        let board = ItemsBoard::new(&dir);
        assert!(board.add("   ", "", "owner", 1).is_err());
        std::fs::write(dir.join(ITEMS_FILE), "{not json").expect("write");
        assert!(board.load().is_empty());
        assert!(board.add("ok", "", "owner", 2).is_ok());
    }

    #[test]
    fn statuses_cycle_and_stale_is_only_for_active_items() {
        assert_eq!(ItemStatus::Open.next(), ItemStatus::InProgress);
        assert_eq!(ItemStatus::Dropped.next(), ItemStatus::Open);
        let active = Item {
            status: ItemStatus::Waiting,
            updated_at: 100,
            ..Item::default()
        };
        assert!(ItemsBoard::is_stale(&active, 5, 100 + 5 * 86_400));
        assert!(!ItemsBoard::is_stale(&active, 5, 100 + 5 * 86_400 - 1));
        let done = Item {
            status: ItemStatus::Done,
            ..active
        };
        assert!(!ItemsBoard::is_stale(&done, 5, 1_000_000_000));
    }
}
