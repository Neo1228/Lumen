//! What the sidebar says about each bot: the latest message, whether it is answering now, unread
//! replies and the list of its conversations.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use lumen_bots::{Bot, ConnectorKind, ConversationSummary, conversation_summary, one_line};

use super::BotsUi;
use crate::State;

/// Platform conversations listed under one expanded bot.
const MAX_CHATS: usize = 5;
/// The log stem of the home chat.
const HOME: &str = "home";

/// One conversation nested under a bot row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotChatRow {
    /// Log stem; `home` for the home chat.
    pub key: String,
    /// Empty for the home chat, which the view names in the display language.
    pub title: String,
    pub platform: Option<ConnectorKind>,
    pub last_at: u64,
    pub working: bool,
}

/// Cached log summaries, refreshed by the poll so drawing never touches the disk.
#[derive(Default)]
pub(crate) struct ActivityCache {
    /// Written only through the methods below, so `revision` follows it.
    logs: HashMap<String, Vec<(String, ConversationSummary)>>,
    /// Counts the changes of `logs`: the poll compares this instead of hashing every summary.
    revision: u64,
    files: HashMap<PathBuf, (SystemTime, Option<ConversationSummary>)>,
    /// Conversations a scene shows as being answered, by bot id.
    pub(crate) scene_working: HashMap<String, Vec<String>>,
}

impl ActivityCache {
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    /// Scenes: the conversations of one bot, without a disk behind them.
    pub(super) fn set_bot_logs(&mut self, bot: String, logs: Vec<(String, ConversationSummary)>) {
        self.logs.insert(bot, logs);
        self.revision += 1;
    }
}

impl BotsUi {
    /// Read the conversation logs that changed since the last look.
    pub(crate) fn refresh_logs(&mut self) {
        if self.scene {
            return;
        }
        let mut logs = HashMap::new();
        for bot in &self.bots {
            let dir = self.store.home_dir(bot).join("chats");
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut found = Vec::new();
            for path in entries.flatten().map(|entry| entry.path()) {
                if path.extension().is_none_or(|ext| ext != "jsonl") {
                    continue;
                }
                let Ok(at) = path.metadata().and_then(|meta| meta.modified()) else {
                    continue;
                };
                let summary = match self.activity.files.get(&path) {
                    Some((seen, summary)) if *seen == at => summary.clone(),
                    _ => {
                        let summary = conversation_summary(&path);
                        self.activity
                            .files
                            .insert(path.clone(), (at, summary.clone()));
                        summary
                    }
                };
                if let (Some(stem), Some(summary)) = (path.file_stem(), summary) {
                    found.push((stem.to_string_lossy().into_owned(), summary));
                }
            }
            found.sort_by(|a, b| b.1.last_at.cmp(&a.1.last_at).then_with(|| a.0.cmp(&b.0)));
            logs.insert(bot.id.clone(), found);
        }
        if logs != self.activity.logs {
            self.activity.logs = logs;
            self.activity.revision += 1;
        }
    }
}

/// The parts of a bot row that come from its conversations.
pub(super) struct Activity {
    pub(super) preview: String,
    pub(super) last_at: u64,
    pub(super) working: bool,
    pub(super) unread: bool,
    pub(super) chats: Vec<BotChatRow>,
}

impl State {
    /// The home chat's latest message, when the chat session exists and holds one.
    fn home_session_summary(&self, bot: &Bot) -> Option<ConversationSummary> {
        if bot.home_session.is_empty() {
            return None;
        }
        let session = self
            .chats
            .sessions
            .iter()
            .find(|s| s.id == bot.home_session)?;
        let last = session.messages.iter().rev().find(|m| !m.text.is_empty())?;
        Some(ConversationSummary {
            title: String::new(),
            preview: one_line(&last.text),
            last_at: session.updated,
            from_bot: last.role == lumen_core::session::RoleKind::Assistant,
        })
    }

    fn home_turn_running(&self, bot: &Bot) -> bool {
        !bot.home_session.is_empty() && self.chat.turn.busy_in(&bot.home_session)
    }

    /// The newest message across a bot's home chat and platform conversations.
    fn latest(&self, bot: &Bot) -> Option<ConversationSummary> {
        let logged = self
            .automation
            .bots
            .activity
            .logs
            .get(&bot.id)
            .and_then(|logs| logs.first())
            .map(|(_, summary)| summary.clone());
        [self.home_session_summary(bot), logged]
            .into_iter()
            .flatten()
            .max_by_key(|summary| summary.last_at)
    }

    pub(super) fn bot_activity(&self, bot: &Bot) -> Activity {
        let mut working = self.automation.bots.manager.active_conversations(&bot.id);
        if let Some(seeded) = self.automation.bots.activity.scene_working.get(&bot.id) {
            working.extend(seeded.iter().cloned());
        }
        if self.home_turn_running(bot) {
            working.push(HOME.to_owned());
        }
        let logs = self.automation.bots.activity.logs.get(&bot.id);
        let home_logged = logs
            .and_then(|logs| logs.iter().find(|(key, _)| key == HOME))
            .map_or(0, |(_, summary)| summary.last_at);
        let home_session = self
            .home_session_summary(bot)
            .map_or(0, |summary| summary.last_at);
        let mut chats = vec![BotChatRow {
            key: HOME.to_owned(),
            title: String::new(),
            platform: None,
            last_at: home_logged.max(home_session),
            working: working.iter().any(|key| key == HOME),
        }];
        chats.extend(
            logs.into_iter()
                .flatten()
                .filter(|(key, _)| key != HOME)
                .take(MAX_CHATS)
                .map(|(key, summary)| {
                    let platform = ConnectorKind::ALL
                        .into_iter()
                        .find(|kind| key.split('-').next() == Some(kind.slug()));
                    BotChatRow {
                        key: key.clone(),
                        title: if summary.title.is_empty() {
                            platform.map_or_else(|| key.clone(), |kind| kind.title().to_owned())
                        } else {
                            summary.title.clone()
                        },
                        platform,
                        last_at: summary.last_at,
                        working: working.contains(key),
                    }
                }),
        );
        let latest = self.latest(bot);
        let seen = self.automation.bots.prefs.seen.get(&bot.id).copied();
        let viewing = self
            .active_session()
            .is_some_and(|session| session.id == bot.home_session);
        Activity {
            unread: !viewing
                && latest
                    .as_ref()
                    .is_some_and(|l| l.from_bot && seen.is_some_and(|at| l.last_at > at)),
            last_at: latest.as_ref().map_or(0, |l| l.last_at),
            preview: latest.map(|l| l.preview).unwrap_or_default(),
            working: !working.is_empty(),
            chats,
        }
    }

    /// Remember that the owner has seen everything a bot said so far.
    pub(crate) fn bots_mark_seen(&mut self, id: &str) {
        let Some(at) = self
            .automation
            .bots
            .bots
            .iter()
            .find(|bot| bot.id == id)
            .and_then(|bot| self.latest(bot))
            .map(|latest| latest.last_at)
        else {
            return;
        };
        if self.automation.bots.prefs.seen.get(id) != Some(&at) {
            self.automation.bots.prefs.seen.insert(id.to_owned(), at);
            self.automation.bots.save_prefs();
        }
    }

    /// Start the unread line at what already exists for bots seen for the first time, and keep it
    /// current for the home chat on screen.
    pub(crate) fn bots_baseline_seen(&mut self) {
        let active = self.active_session().map(|session| session.id.clone());
        let updates: Vec<(String, u64)> = self
            .automation
            .bots
            .bots
            .iter()
            .filter_map(|bot| {
                let at = self.latest(bot).map_or(0, |latest| latest.last_at);
                let seen = self.automation.bots.prefs.seen.get(&bot.id);
                let viewing = active.as_deref() == Some(bot.home_session.as_str());
                (seen.is_none() || (viewing && seen != Some(&at))).then(|| (bot.id.clone(), at))
            })
            .collect();
        if !updates.is_empty() {
            self.automation.bots.prefs.seen.extend(updates);
            self.automation.bots.save_prefs();
        }
    }
}
