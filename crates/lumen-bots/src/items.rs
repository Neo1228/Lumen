//! The items board: one list of work items per bot, stored in its home folder
//! (`items.json`). Each item has a status the owner and the bot move between columns.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ids::new_id;

/// File under the bot's home folder.
pub(crate) const ITEMS_FILE: &str = "items.json";
/// Most items one bot keeps.
pub(crate) const ITEMS_CAP: usize = 200;
/// Longest item title, in characters.
pub const TITLE_MAX: usize = 160;
/// Longest item note, in characters.
pub(crate) const DETAIL_MAX: usize = 2_000;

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

/// Most comments one item keeps.
pub(crate) const COMMENTS_CAP: usize = 100;
/// Longest comment, in characters.
pub(crate) const COMMENT_MAX: usize = 2_000;
/// Most links one item keeps.
pub(crate) const LINKS_CAP: usize = 20;
/// Longest link, in characters.
pub(crate) const LINK_MAX: usize = 300;

/// One comment on an item, from the owner or a bot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemComment {
    pub at: u64,
    /// Who wrote it (`you`, or a bot name).
    pub author: String,
    pub text: String,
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
    /// Who is on it: empty (nobody), `you`, or a bot name.
    pub assignee: String,
    /// Due day as Unix seconds at 00:00 UTC (0 = none).
    pub due: u64,
    /// Web links related to the item.
    pub links: Vec<String>,
    pub comments: Vec<ItemComment>,
}

/// Unix seconds at 00:00 UTC of a `YYYY-MM-DD` day; `None` when it is not a real date.
#[must_use]
pub fn parse_day(text: &str) -> Option<u64> {
    let mut parts = text.trim().split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1970..=9999).contains(&year) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let longest = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if !(1..=longest).contains(&day) {
        return None;
    }
    // Days from civil (proleptic Gregorian), epoch 1970-01-01.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days).ok().map(|d| d * 86_400)
}

/// `YYYY-MM-DD` of Unix seconds (UTC); the inverse of [`parse_day`].
#[must_use]
pub fn day_text(secs: u64) -> String {
    let days = i64::try_from(secs / 86_400).unwrap_or(0) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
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

    /// Load the items. A missing file is an empty board. A file that cannot be parsed is copied
    /// to `items.json.corrupt` first and the board starts empty, so it never blocks the bot and
    /// the next save cannot silently destroy the old board.
    #[must_use]
    pub fn load(&self) -> Vec<Item> {
        let path = self.path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            if path.exists() {
                lumen_core::fsutil::preserve_corrupt(&path);
            }
            return Vec::new();
        };
        match serde_json::from_str::<Vec<Item>>(&text) {
            Ok(items) => items.into_iter().take(ITEMS_CAP).collect(),
            Err(_) => {
                lumen_core::fsutil::preserve_corrupt(&path);
                Vec::new()
            }
        }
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
            ..Item::default()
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

    fn change(
        &self,
        id: &str,
        now: u64,
        apply: impl FnOnce(&mut Item) -> Result<(), String>,
    ) -> Result<bool, String> {
        let mut items = self.load();
        let Some(item) = items.iter_mut().find(|item| item.id == id) else {
            return Ok(false);
        };
        apply(item)?;
        item.updated_at = now;
        self.save(&items).map_err(|err| err.to_string())?;
        Ok(true)
    }

    /// Add a comment to `id`.
    ///
    /// # Errors
    /// Refusals (empty text, too many comments) and I/O failures.
    pub fn add_comment(
        &self,
        id: &str,
        author: &str,
        text: &str,
        now: u64,
    ) -> Result<bool, String> {
        let text = clip(text.trim().to_owned(), COMMENT_MAX);
        if text.is_empty() {
            return Err("a comment needs text".to_owned());
        }
        let author = clip(normalize(author), 80);
        self.change(id, now, |item| {
            if item.comments.len() >= COMMENTS_CAP {
                return Err("this item has too many comments".to_owned());
            }
            item.comments.push(ItemComment {
                at: now,
                author,
                text,
            });
            Ok(())
        })
    }

    /// Set who is on `id` (empty clears it).
    ///
    /// # Errors
    /// I/O failures.
    pub fn set_assignee(&self, id: &str, assignee: &str, now: u64) -> Result<bool, String> {
        let assignee = clip(normalize(assignee), 80);
        self.change(id, now, |item| {
            item.assignee = assignee;
            Ok(())
        })
    }

    /// Set the due day of `id` from `YYYY-MM-DD` (empty clears it).
    ///
    /// # Errors
    /// A text that is not a real date, and I/O failures.
    pub fn set_due(&self, id: &str, day: &str, now: u64) -> Result<bool, String> {
        let due = if day.trim().is_empty() {
            0
        } else {
            parse_day(day).ok_or_else(|| "use a date such as 2026-03-31".to_owned())?
        };
        self.change(id, now, |item| {
            item.due = due;
            Ok(())
        })
    }

    /// Add a web link to `id`.
    ///
    /// # Errors
    /// A link that is not http(s), a duplicate or a full list, and I/O failures.
    pub fn add_link(&self, id: &str, link: &str, now: u64) -> Result<bool, String> {
        let link = link.trim().to_owned();
        let scheme_ok = link.starts_with("https://") || link.starts_with("http://");
        if !scheme_ok || link.chars().count() > LINK_MAX || link.contains(char::is_whitespace) {
            return Err("enter a web link that starts with https://".to_owned());
        }
        self.change(id, now, |item| {
            if item.links.contains(&link) {
                return Err("that link is already on the item".to_owned());
            }
            if item.links.len() >= LINKS_CAP {
                return Err("this item has too many links".to_owned());
            }
            item.links.push(link);
            Ok(())
        })
    }

    /// Remove a link from `id`.
    ///
    /// # Errors
    /// I/O failures.
    pub fn remove_link(&self, id: &str, link: &str, now: u64) -> Result<bool, String> {
        self.change(id, now, |item| {
            item.links.retain(|existing| existing != link);
            Ok(())
        })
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
    use lumen_common::testutil::TestDir;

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
    fn comments_links_assignee_and_due_are_kept_and_validated() {
        let dir = TestDir::new("bot-items-meta");
        let board = ItemsBoard::new(&dir);
        let item = board.add("Ship", "", "owner", 1).expect("add");
        assert!(board.add_comment(&item.id, "you", "  ", 2).is_err());
        assert!(
            board
                .add_comment(&item.id, "you", "looks good", 3)
                .expect("c")
        );
        assert!(board.add_link(&item.id, "ftp://x", 4).is_err());
        assert!(board.add_link(&item.id, "https://a.test/1", 4).expect("l"));
        assert!(board.add_link(&item.id, "https://a.test/1", 5).is_err());
        assert!(board.set_assignee(&item.id, "Mina", 6).expect("a"));
        assert!(board.set_due(&item.id, "2024-02-30", 7).is_err());
        assert!(board.set_due(&item.id, "2024-02-29", 7).expect("d"));
        let saved = board.load().remove(0);
        assert_eq!(saved.comments.len(), 1);
        assert_eq!(
            (saved.assignee.as_str(), saved.due),
            ("Mina", 1_709_164_800)
        );
        assert_eq!(day_text(1_709_164_800), "2024-02-29");
        assert!(
            board
                .remove_link(&item.id, "https://a.test/1", 8)
                .expect("r")
        );
        assert!(board.load()[0].links.is_empty());
        assert!(!board.add_comment("nope", "you", "x", 9).expect("missing"));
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
