//! Persistence of the bot list (`bots.json`) and creation and removal of home folders.

use std::io;
use std::path::{Path, PathBuf};

use lumen_provider::record;
use serde_json::Value;

use crate::home;
use crate::ids::new_id;
use crate::model::{self, Bot, MAX_BOTS, NAME_MAX};
use crate::templates::{self, Template};

/// The file that lists every bot.
pub const LIST_FILE: &str = "bots.json";

/// Why a store operation failed.
#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    TooMany,
    Missing,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
            Self::TooMany => write!(f, "you can have at most {MAX_BOTS} bots"),
            Self::Missing => f.write_str("no such bot"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// The bots directory.
#[derive(Clone, Debug)]
pub struct BotStore {
    root: PathBuf,
}

impl BotStore {
    /// A store rooted at `root` (usually `<data>/bots`).
    #[must_use]
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The bots directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The home folder of `bot`.
    #[must_use]
    pub fn home_dir(&self, bot: &Bot) -> PathBuf {
        self.root.join(&bot.folder)
    }

    /// Load the bot list. A file that is not valid JSON is kept aside as `bots.json.corrupt`
    /// and an empty list returned; records that are not objects are dropped, malformed fields
    /// fall back to defaults and folder names are forced back to slugs.
    #[must_use]
    pub fn load(&self) -> Vec<Bot> {
        let path = self.root.join(LIST_FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Vec::new();
        };
        let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&text) else {
            lumen_core::fsutil::preserve_corrupt(&path);
            return Vec::new();
        };
        let mut bots: Vec<Bot> = Vec::new();
        for value in &items {
            let Some(mut bot) = model::salvage(value) else {
                continue;
            };
            if bot.id.is_empty() {
                bot.id = new_id("bot");
            }
            if bots.iter().any(|other| other.id == bot.id) {
                continue;
            }
            bot.name = model::clean_name(&bot.name);
            if bot.name.is_empty() {
                bot.name = "Bot".to_owned();
            }
            if bot.folder != model::slugify(&bot.folder) || bot.folder.is_empty() {
                bot.folder = model::slugify(if bot.folder.is_empty() {
                    &bot.name
                } else {
                    &bot.folder
                });
            }
            bots.push(bot);
        }
        bots.truncate(MAX_BOTS);
        bots
    }

    /// Save the list atomically.
    ///
    /// # Errors
    /// Fails when the directory or file cannot be written.
    pub fn save(&self, bots: &[Bot]) -> io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        let text = serde_json::to_string_pretty(bots).map_err(io::Error::other)?;
        lumen_core::fsutil::write_private(&self.root.join(LIST_FILE), text)
    }

    /// Reserve a folder named after `slug` (`slug`, `slug-2`, …) with `create_dir`, so two
    /// bots can never share one.
    fn reserve_folder(&self, slug: &str) -> io::Result<String> {
        std::fs::create_dir_all(&self.root)?;
        for n in 1..1000 {
            let name = if n == 1 {
                slug.to_owned()
            } else {
                format!("{slug}-{n}")
            };
            match std::fs::create_dir(self.root.join(&name)) {
                Ok(()) => return Ok(name),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
        }
        Err(io::Error::other("no free bot folder name"))
    }

    /// Create a bot named `name` (made unique), build its home folder and save the list. A
    /// `template` fills the soul, skills, schedules and instructions.
    ///
    /// # Errors
    /// [`StoreError::TooMany`] past [`MAX_BOTS`]; I/O failures.
    pub fn create(
        &self,
        bots: &mut Vec<Bot>,
        name: &str,
        template: Option<&Template>,
        now: u64,
    ) -> Result<Bot, StoreError> {
        self.create_in(bots, name, template, now, false)
    }

    /// Like [`BotStore::create`], installing the Korean template skill text when `korean`.
    ///
    /// # Errors
    /// [`StoreError::TooMany`] past [`MAX_BOTS`]; I/O failures.
    pub fn create_in(
        &self,
        bots: &mut Vec<Bot>,
        name: &str,
        template: Option<&Template>,
        now: u64,
        korean: bool,
    ) -> Result<Bot, StoreError> {
        if bots.len() >= MAX_BOTS {
            return Err(StoreError::TooMany);
        }
        let taken: Vec<String> = bots.iter().map(|bot| bot.name.clone()).collect();
        let wanted = model::clean_name(name);
        let wanted = if wanted.is_empty() {
            template
                .map_or("New bot", |t| t.name)
                .chars()
                .take(NAME_MAX)
                .collect()
        } else {
            wanted
        };
        let name = model::free_name(&wanted, &taken);
        let mut bot = Bot {
            id: new_id("bot"),
            name: name.clone(),
            created_at: now,
            ..Bot::default()
        };
        bot.folder = self.reserve_folder(&model::slugify(&name))?;
        let dir = self.home_dir(&bot);
        home::init(&dir, &name)?;
        if let Some(template) = template {
            templates::apply(&mut bot, template, now);
            home::write_checked(
                &dir.join(home::SOUL_FILE),
                &templates::soul_text(&name, template),
                None,
            )
            .map_err(|err| io::Error::other(err.to_string()))?;
            for skill in template.skill_assets() {
                install_skill(&dir, skill, korean)?;
            }
        }
        bots.push(bot.clone());
        self.save(bots)?;
        Ok(bot)
    }

    /// Remove the bot from the list and, when `delete_files`, its home folder.
    ///
    /// # Errors
    /// [`StoreError::Missing`] for an unknown id; I/O failures.
    pub fn remove(
        &self,
        bots: &mut Vec<Bot>,
        id: &str,
        delete_files: bool,
    ) -> Result<(), StoreError> {
        let at = bots
            .iter()
            .position(|bot| bot.id == id)
            .ok_or(StoreError::Missing)?;
        let bot = bots.remove(at);
        self.save(bots)?;
        self.purge_restore_points(bots, &bot);
        // The messages it took and never started hold what people wrote to it.
        let _ = std::fs::remove_file(crate::backlog::path(&self.root.join("state"), &bot.id));
        if delete_files && bot.folder == model::slugify(&bot.folder) && !bot.folder.is_empty() {
            match std::fs::remove_dir_all(self.root.join(&bot.folder)) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }
        Ok(())
    }

    /// The data folder the bots' folder lies in.
    pub(crate) fn data_dir(&self) -> &Path {
        self.root.parent().unwrap_or(&self.root)
    }

    /// Remove the restore copies of the conversations of `bot`, which is no longer in `bots`:
    /// they hold the bytes of the files its turns changed.
    fn purge_restore_points(&self, bots: &[Bot], bot: &Bot) {
        let Some(data_dir) = self.root.parent() else {
            return;
        };
        let prefix = |folder: &str| record::restore_dir_name(&format!("bot-{folder}-"));
        let own = prefix(&bot.folder);
        // Another bot's folder may begin like this one's: its conversations are left alone.
        let others: Vec<String> = bots
            .iter()
            .map(|other| prefix(&other.folder))
            .filter(|other| other.len() >= own.len())
            .collect();
        record::purge_restore_points(data_dir, |name| {
            name.starts_with(&own) && !others.iter().any(|other| name.starts_with(other.as_str()))
        });
    }
}

/// Write one bundled skill as `skills/<name>/SKILL.md` in `dir`.
fn install_skill(dir: &Path, skill: &templates::SkillAsset, korean: bool) -> io::Result<()> {
    let folder = dir.join("skills").join(skill.name);
    std::fs::create_dir_all(&folder)?;
    let (summary, body) = (skill.summary_in(korean), skill.body_in(korean));
    let text = format!(
        "---\nname: {}\ndescription: {}\n---\n\n{}",
        skill.name, summary, body
    );
    lumen_core::fsutil::write_atomic(&folder.join("SKILL.md"), text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    #[test]
    fn create_builds_home_and_persists() {
        let dir = TestDir::new("bots-create");
        let store = BotStore::new(dir.join("bots"));
        let mut bots = Vec::new();
        let first = store.create(&mut bots, "Ada", None, 10).expect("create");
        let second = store.create(&mut bots, "ada", None, 11).expect("create");
        assert_eq!(second.name, "ada 2");
        assert_ne!(first.folder, second.folder);
        assert!(store.home_dir(&first).join(home::SOUL_FILE).is_file());
        let loaded = store.load();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].id, first.id);
    }

    #[test]
    fn template_bots_get_soul_skills_and_paused_schedules() {
        let dir = TestDir::new("bots-template");
        let store = BotStore::new(dir.join("bots"));
        let mut bots = Vec::new();
        let template = templates::find("pr-review").expect("template");
        let bot = store
            .create(&mut bots, "", Some(template), 1)
            .expect("create");
        assert_eq!(bot.name, "Pull request review");
        let home_dir = store.home_dir(&bot);
        let soul = std::fs::read_to_string(home_dir.join(home::SOUL_FILE)).expect("soul");
        assert!(soul.starts_with("# Pull request review") && !home::is_starter_soul(&soul));
        let skill = std::fs::read_to_string(home_dir.join("skills/pr-review-checklist/SKILL.md"))
            .expect("skill");
        assert!(skill.starts_with("---\nname: pr-review-checklist\n"));
    }

    #[test]
    fn corrupt_list_is_kept_aside_and_bad_folders_are_repaired() {
        let dir = TestDir::new("bots-corrupt");
        let root = dir.join("bots");
        std::fs::create_dir_all(&root).expect("dir");
        std::fs::write(root.join(LIST_FILE), "{broken").expect("write");
        let store = BotStore::new(root.clone());
        assert!(store.load().is_empty());
        assert!(root.join("bots.json.corrupt").is_file());
        std::fs::write(
            root.join(LIST_FILE),
            r#"[{"id":"a","name":"X","folder":"../../etc"},{"id":"a","name":"dup"},7,{"name":"No id"}]"#,
        )
        .expect("write");
        let bots = store.load();
        assert_eq!(bots.len(), 2);
        assert_eq!(bots[0].folder, "etc");
        assert!(bots[1].id.starts_with("bot_"));
    }

    #[test]
    fn remove_deletes_files_only_when_asked() {
        let dir = TestDir::new("bots-remove");
        let store = BotStore::new(dir.join("bots"));
        let mut bots = Vec::new();
        let a = store.create(&mut bots, "A", None, 1).expect("create");
        let b = store.create(&mut bots, "B", None, 1).expect("create");
        store.remove(&mut bots, &a.id, false).expect("remove");
        assert!(store.home_dir(&a).is_dir());
        store.remove(&mut bots, &b.id, true).expect("remove");
        assert!(!store.home_dir(&b).exists());
        assert!(matches!(
            store.remove(&mut bots, "nope", true),
            Err(StoreError::Missing)
        ));
        assert!(store.load().is_empty());
    }

    #[test]
    fn the_list_is_capped() {
        let dir = TestDir::new("bots-cap");
        let store = BotStore::new(dir.join("bots"));
        let mut bots = Vec::new();
        for n in 0..MAX_BOTS {
            store
                .create(&mut bots, &format!("b{n}"), None, 1)
                .expect("create");
        }
        assert!(matches!(
            store.create(&mut bots, "extra", None, 1),
            Err(StoreError::TooMany)
        ));
    }

    #[test]
    fn removing_a_bot_drops_its_restore_copies_and_no_one_elses() {
        let dir = TestDir::new("bots-restore");
        let store = BotStore::new(dir.join("bots"));
        let mut bots = Vec::new();
        let first = store.create(&mut bots, "Ada", None, 10).expect("create");
        let second = store.create(&mut bots, "Ada", None, 11).expect("create");
        let point = |session: String| {
            let point = dir.join("restore").join(session).join("1-000000");
            std::fs::create_dir_all(&point).expect("point");
            point
        };
        let own = point(format!("bot-{}-chat", first.folder));
        let other = point(format!("bot-{}-chat", second.folder));
        store.remove(&mut bots, &first.id, false).expect("remove");
        assert!(!own.exists() && other.exists(), "{own:?} {other:?}");
    }
}
