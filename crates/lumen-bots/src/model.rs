//! The bot record and its parts. Records are parsed tolerantly: a malformed field falls back to
//! its default and an unknown field is kept, so one bad value never loses a bot.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Longest bot name, in characters.
pub const NAME_MAX: usize = 48;
/// Most bots one data directory keeps.
pub const MAX_BOTS: usize = 32;
/// Days after which an untouched work item counts as stale.
pub const DEFAULT_STALE_DAYS: u32 = 5;
/// Messages a sender may send per minute before the bot asks them to slow down.
pub const DEFAULT_RATE_PER_MINUTE: u32 = 6;

/// How much the bot may do on its own in a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotMode {
    /// Read and plan only. The default: a chat message alone never edits files or runs commands.
    #[default]
    Plan,
    /// Edit files; risky commands wait for the owner's yes in the same chat (no answer denies).
    Build,
    /// Run everything without asking.
    Full,
}

impl BotMode {
    /// Every mode, least to most permissive.
    pub const ALL: [Self; 3] = [Self::Plan, Self::Build, Self::Full];

    /// The mode's stored and spoken name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Build => "build",
            Self::Full => "full",
        }
    }
}

/// Which agent runs the bot's turns. Empty fields follow the app's chat defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotAgent {
    pub provider: String,
    pub model: String,
    /// Reasoning effort name; empty keeps the model default.
    pub effort: String,
    pub mode: BotMode,
}

/// Where the bot works.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BotScope {
    /// Its own home folder (SOUL.md, MEMORY.md, notes).
    #[default]
    Home,
    /// An existing project folder.
    Project { path: String },
    /// A git worktree of `repo` on its own branch, created on first use.
    Worktree {
        repo: String,
        #[serde(default)]
        base: String,
    },
}

/// A prompt the bot runs by itself on a cron schedule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotSchedule {
    pub id: String,
    pub label: String,
    /// Five-field cron text or a preset (see the automations schedule grammar).
    pub schedule: String,
    pub prompt: String,
    pub enabled: bool,
    /// Unix seconds of the last run (0 = never).
    pub last_run: u64,
}

impl Default for BotSchedule {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            schedule: "0 9 * * 1-5".to_owned(),
            prompt: String::new(),
            enabled: false,
            last_run: 0,
        }
    }
}

/// A chat service a bot can listen on.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorKind {
    #[default]
    Telegram,
    Slack,
    Discord,
    /// Lark, the international edition of the Feishu suite.
    Lark,
    /// Feishu, the suite hosted in China.
    Feishu,
    /// The Messages app on this Mac (the owner's own conversation).
    #[serde(rename = "imessage")]
    IMessage,
}

impl ConnectorKind {
    /// Every connector, in the order the UI lists them.
    pub const ALL: [Self; 6] = [
        Self::Telegram,
        Self::Slack,
        Self::Discord,
        Self::Lark,
        Self::Feishu,
        Self::IMessage,
    ];

    /// Stable lowercase name used in files, secret accounts and keys.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Telegram => "telegram",
            Self::Slack => "slack",
            Self::Discord => "discord",
            Self::Lark => "lark",
            Self::Feishu => "feishu",
            Self::IMessage => "imessage",
        }
    }

    /// Display name.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Telegram => "Telegram",
            Self::Slack => "Slack",
            Self::Discord => "Discord",
            Self::Lark => "Lark",
            Self::Feishu => "Feishu",
            Self::IMessage => "iMessage",
        }
    }

    /// Longest reply one message may carry, in characters.
    #[must_use]
    pub const fn message_limit(self) -> usize {
        match self {
            Self::Telegram => 4096,
            Self::Slack => 3900,
            Self::Discord => 2000,
            // The IM API accepts up to 150 KB of text; stay far below it so a reply stays readable.
            Self::Lark | Self::Feishu => 4000,
            Self::IMessage => 4000,
        }
    }

    /// Secret fields this connector needs (name, label).
    #[must_use]
    pub const fn secret_fields(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Telegram => &[("bot_token", "Bot token")],
            Self::Slack => &[
                ("app_token", "App-level token (xapp-)"),
                ("bot_token", "Bot token (xoxb-)"),
                ("config_token", "Configuration token (xoxe-)"),
            ],
            Self::Discord => &[("bot_token", "Bot token")],
            Self::Lark | Self::Feishu => &[("app_id", "App id"), ("app_secret", "App secret")],
            // The Messages app signs in for the bot; nothing to store.
            Self::IMessage => &[],
        }
    }

    /// The kind named `text`, any case.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.slug().eq_ignore_ascii_case(text.trim()))
    }
}

/// One connector bound to a bot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectorConfig {
    pub kind: ConnectorKind,
    pub enabled: bool,
    /// Chats (Telegram chat id, Slack channel id, Discord channel id) that may talk to the bot.
    pub allowed_chats: Vec<String>,
    /// Users that may talk to the bot from any chat.
    pub allowed_users: Vec<String>,
    /// Messages per sender per minute (0 = the default).
    pub rate_per_minute: u32,
    /// API base override for self-hosted gateways and tests; empty = the real service.
    pub endpoint: String,
    /// In group chats, answer only messages that mention the bot or reply to it.
    pub mention_only: bool,
}

impl Default for ConnectorConfig {
    fn default() -> Self {
        Self {
            kind: ConnectorKind::Telegram,
            enabled: true,
            allowed_chats: Vec::new(),
            allowed_users: Vec::new(),
            rate_per_minute: 0,
            endpoint: String::new(),
            mention_only: true,
        }
    }
}

impl ConnectorConfig {
    /// A fresh, enabled connector with an empty allow-list (nobody may ask yet).
    #[must_use]
    pub fn new(kind: ConnectorKind) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    /// The per-sender rate in effect.
    #[must_use]
    pub fn rate(&self) -> u32 {
        if self.rate_per_minute == 0 {
            DEFAULT_RATE_PER_MINUTE
        } else {
            self.rate_per_minute
        }
    }

    /// Whether a message from `user` in `chat` is allowed through.
    #[must_use]
    pub fn allows(&self, chat: &str, user: &str) -> bool {
        self.allowed_chats.iter().any(|id| id == chat)
            || self.allowed_users.iter().any(|id| id == user)
    }
}

/// A proactive scan the bot runs on a schedule: it reads its workspace and writes a report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookAround {
    pub enabled: bool,
    /// Five-field cron text.
    pub schedule: String,
    /// What to look for; empty uses the default brief.
    pub prompt: String,
    /// Unix seconds of the last run (0 = never).
    pub last_run: u64,
}

impl Default for LookAround {
    fn default() -> Self {
        Self {
            enabled: false,
            schedule: "0 9 * * 1-5".to_owned(),
            prompt: String::new(),
            last_run: 0,
        }
    }
}

/// Polling configured repositories for pull-request changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrWatch {
    pub enabled: bool,
    /// `owner/name` repositories.
    pub repos: Vec<String>,
    /// Seconds between polls (0 = the default of 300).
    pub interval_secs: u64,
    /// Unix seconds of the last poll.
    pub last_poll: u64,
    /// GitHub-compatible API base; empty = `https://api.github.com`.
    pub endpoint: String,
    /// What the last poll saw, so only changes trigger a run.
    pub seen: Vec<SeenPr>,
}

impl PrWatch {
    /// Polling period in seconds.
    #[must_use]
    pub const fn interval(&self) -> u64 {
        if self.interval_secs == 0 {
            300
        } else {
            self.interval_secs
        }
    }
}

/// One open pull request remembered from the last poll.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeenPr {
    pub repo: String,
    pub number: u64,
    pub updated_at: String,
    pub title: String,
}

/// A service that can deliver webhooks to a bot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookProvider {
    GitHub,
    Linear,
}

impl WebhookProvider {
    /// Every provider, in list order.
    pub const ALL: [Self; 2] = [Self::GitHub, Self::Linear];

    /// Stable lowercase name.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::Linear => "linear",
        }
    }

    /// Display name.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::Linear => "Linear",
        }
    }

    /// The provider named `text`, any case.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.slug().eq_ignore_ascii_case(text.trim()))
    }
}

/// One webhook a bot accepts. The signing secret lives in the secret store, never here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookConfig {
    pub id: String,
    pub provider: WebhookProvider,
    pub enabled: bool,
    /// Event names accepted (such as `pull_request` or `Issue`); empty accepts all.
    pub events: Vec<String>,
}

impl Default for WebhookConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            provider: WebhookProvider::GitHub,
            enabled: true,
            events: Vec::new(),
        }
    }
}

/// A bot: a named, persistent agent teammate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bot {
    pub id: String,
    pub name: String,
    /// Folder name under the bots directory (a slug, never a path).
    pub folder: String,
    pub agent: BotAgent,
    pub scope: BotScope,
    /// Standing instructions added after the soul.
    pub instructions: String,
    pub paused: bool,
    /// Template the bot was created from (empty = blank).
    pub template: String,
    pub schedules: Vec<BotSchedule>,
    pub connectors: Vec<ConnectorConfig>,
    /// Desktop notifications for this bot's events.
    pub notifications: bool,
    pub notify_needs_permission: bool,
    pub notify_task_complete: bool,
    pub notify_could_not_finish: bool,
    pub stale_after_days: u32,
    /// Proactive workspace scan on a schedule.
    pub look_around: LookAround,
    /// Tool names the bot may use; empty means whatever its agent allows.
    pub tools: Vec<String>,
    /// MCP server names the bot may use; empty means every server configured for it.
    pub mcp_servers: Vec<String>,
    /// Pull-request polling.
    pub pr_watch: PrWatch,
    /// Webhooks accepted for this bot.
    pub webhooks: Vec<WebhookConfig>,
    /// Id of the Lumen chat session bound to this bot's home chat (empty = none yet).
    pub home_session: String,
    /// Uploaded avatar file name in the bot home (`avatar.png`, ...); empty draws the letter tile.
    pub avatar: String,
    pub created_at: u64,
    /// Fields written by a newer build, kept so saving never drops them.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for Bot {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            folder: String::new(),
            agent: BotAgent::default(),
            scope: BotScope::default(),
            instructions: String::new(),
            paused: false,
            template: String::new(),
            schedules: Vec::new(),
            connectors: Vec::new(),
            notifications: true,
            notify_needs_permission: true,
            notify_task_complete: true,
            notify_could_not_finish: true,
            stale_after_days: DEFAULT_STALE_DAYS,
            look_around: LookAround::default(),
            tools: Vec::new(),
            mcp_servers: Vec::new(),
            pr_watch: PrWatch::default(),
            webhooks: Vec::new(),
            home_session: String::new(),
            avatar: String::new(),
            created_at: 0,
            extra: BTreeMap::new(),
        }
    }
}

impl Bot {
    /// Whether outside text (connector, webhook, PR watch) reaches a bot that may change files.
    #[must_use]
    pub fn takes_remote_input_with_writes(&self) -> bool {
        self.agent.mode != BotMode::Plan
            && (self.connectors.iter().any(|c| c.enabled)
                || self.webhooks.iter().any(|w| w.enabled)
                || self.pr_watch.enabled)
    }

    /// The configuration of the connector `kind`, if any.
    #[must_use]
    pub fn connector(&self, kind: ConnectorKind) -> Option<&ConnectorConfig> {
        self.connectors.iter().find(|c| c.kind == kind)
    }

    /// Mutable access to the connector config of `kind`.
    pub fn connector_mut(&mut self, kind: ConnectorKind) -> Option<&mut ConnectorConfig> {
        self.connectors.iter_mut().find(|c| c.kind == kind)
    }

    /// Add the connector of `kind` when missing and return it.
    pub fn ensure_connector(&mut self, kind: ConnectorKind) -> &mut ConnectorConfig {
        let index = match self.connectors.iter().position(|c| c.kind == kind) {
            Some(index) => index,
            None => {
                self.connectors.push(ConnectorConfig::new(kind));
                self.connectors.len() - 1
            }
        };
        &mut self.connectors[index]
    }
}

/// Parse one stored record; fields that fail to parse keep their defaults and a record that is
/// not an object yields `None`.
#[must_use]
pub fn salvage(value: &Value) -> Option<Bot> {
    if let Ok(bot) = serde_json::from_value::<Bot>(value.clone()) {
        return Some(bot);
    }
    let fields = value.as_object()?;
    let mut merged = match serde_json::to_value(Bot::default()) {
        Ok(Value::Object(map)) => map,
        _ => return None,
    };
    for (key, field) in fields {
        let previous = merged.insert(key.clone(), field.clone());
        if serde_json::from_value::<Bot>(Value::Object(merged.clone())).is_err() {
            match previous {
                Some(old) => merged.insert(key.clone(), old),
                None => merged.remove(key),
            };
        }
    }
    serde_json::from_value(Value::Object(merged)).ok()
}

/// The folder slug for `name`: lowercase ASCII letters, digits and single dashes.
#[must_use]
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_end_matches('-');
    if trimmed.is_empty() {
        "bot".to_owned()
    } else {
        trimmed.chars().take(40).collect()
    }
}

/// `New bot`, then `New bot 2`, `New bot 3` … the first name no bot in `taken` uses.
#[must_use]
pub fn free_name(base: &str, taken: &[String]) -> String {
    let base = if base.trim().is_empty() {
        "New bot"
    } else {
        base.trim()
    };
    let used = |candidate: &str| {
        taken
            .iter()
            .any(|name| name.eq_ignore_ascii_case(candidate))
    };
    if !used(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|candidate| !used(candidate))
        .unwrap_or_else(|| base.to_owned())
}

/// A name cut to [`NAME_MAX`] characters with control characters removed.
#[must_use]
pub fn clean_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(NAME_MAX)
        .collect()
}

/// Stable avatar hue (0-359) derived from the bot id, so the avatar never changes.
#[must_use]
pub fn avatar_hue(id: &str) -> u16 {
    let sum = id.bytes().fold(7u32, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(u32::from(byte))
    });
    (sum % 360) as u16
}

/// The avatar letter: the first alphanumeric character of the name, uppercased.
#[must_use]
pub fn avatar_letter(name: &str) -> char {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or('B', |c| c.to_uppercase().next().unwrap_or(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn salvage_keeps_good_fields_and_defaults_bad_ones() {
        let value = json!({
            "id": "bot_1", "name": "Ada", "paused": "yes-please",
            "agent": {"provider": "claude", "mode": "full"},
            "stale_after_days": -3, "future_field": {"a": 1}
        });
        let bot = salvage(&value).expect("object");
        assert_eq!(bot.name, "Ada");
        assert!(!bot.paused);
        assert_eq!(bot.agent.mode, BotMode::Full);
        assert_eq!(bot.stale_after_days, DEFAULT_STALE_DAYS);
        assert_eq!(bot.extra.get("future_field"), Some(&json!({"a": 1})));
    }

    #[test]
    fn salvage_rejects_non_objects_and_round_trips_extras() {
        assert!(salvage(&json!(5)).is_none());
        let bot = salvage(&json!({"id": "b", "x": 1})).expect("object");
        let back = serde_json::to_value(&bot).expect("serialize");
        assert_eq!(back.get("x"), Some(&json!(1)));
    }

    #[test]
    fn names_slugs_and_avatars() {
        assert_eq!(slugify("  Release Notes!! v2 "), "release-notes-v2");
        assert_eq!(slugify("한글"), "bot");
        let taken = vec!["New bot".to_owned(), "new bot 2".to_owned()];
        assert_eq!(free_name("", &taken), "New bot 3");
        assert_eq!(free_name("Ada", &taken), "Ada");
        assert_eq!(clean_name("a\u{7}b").as_str(), "ab");
        assert_eq!(clean_name(&"x".repeat(80)).chars().count(), NAME_MAX);
        assert_eq!(avatar_letter("  ada"), 'A');
        assert_eq!(avatar_hue("bot_1"), avatar_hue("bot_1"));
    }

    #[test]
    fn allow_list_matches_chat_or_user() {
        let mut cfg = ConnectorConfig::new(ConnectorKind::Slack);
        assert!(!cfg.allows("C1", "U1"));
        cfg.allowed_chats.push("C1".into());
        assert!(cfg.allows("C1", "U9") && !cfg.allows("C2", "U9"));
        cfg.allowed_users.push("U9".into());
        assert!(cfg.allows("C2", "U9"));
    }
}
