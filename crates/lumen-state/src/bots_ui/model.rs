//! What the Bots UI keeps: rows, dialog state and saved preferences.

use super::*;

/// Global bot preferences (`<data>/bots/prefs.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotPrefs {
    pub enabled: bool,
    pub cleanup_finished: bool,
    /// Time of the newest message the owner has seen, by bot id.
    pub seen: std::collections::BTreeMap<String, u64>,
}

impl Default for BotPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            cleanup_finished: true,
            seen: std::collections::BTreeMap::new(),
        }
    }
}

/// State of the templates dialog.
#[derive(Clone, Debug, Default)]
pub struct TemplatesUi {
    pub open: bool,
    pub category: Option<Category>,
    pub selected: Option<&'static str>,
    /// Scroll offset of the template list, in pixels.
    pub scroll: f32,
}

/// One row of the sidebar Bots section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotRow {
    pub id: String,
    pub name: String,
    pub running: bool,
    pub paused: bool,
    pub created_at: u64,
    /// Latest message of any of the bot's conversations; empty while it has none.
    pub preview: String,
    /// Time of that message; `0` while there is none.
    pub last_at: u64,
    /// An agent run is answering for this bot now.
    pub working: bool,
    /// The bot said something the owner has not opened.
    pub unread: bool,
    /// Nothing is running or listening for this bot.
    pub sleeping: bool,
    /// The home chat followed by the platform conversations.
    pub chats: Vec<BotChatRow>,
    /// Home chat session id (empty when none yet) and its title.
    pub home_session: String,
    pub home_title: String,
}

/// One agent a bot can use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentChoice {
    pub provider: String,
    pub model: String,
    pub label: String,
}

pub(crate) struct BotsUi {
    pub(super) store: BotStore,
    pub(super) secrets: Arc<KeychainSecretStore>,
    pub(super) manager: BotManager,
    /// Declared after `manager`: hosts stop before the lock is released.
    pub(super) lease: ServiceLease,
    pub(super) data_dir: PathBuf,
    /// `bots.json`, `prefs.json`, `rooms.json` and `automations.json` as last read.
    pub(super) disk: [Stamp; 4],
    pub(super) restarts: Restarts,
    pub(super) hub: Arc<Hub>,
    pub(crate) bots: Vec<Bot>,
    pub(crate) prefs: BotPrefs,
    pub(crate) selected: Option<String>,
    /// Card of the items board the Previous/Next item shortcuts stand on.
    pub(crate) selected_item: Option<String>,
    pub(crate) templates: TemplatesUi,
    /// New bot dialog open.
    pub(crate) new_open: bool,
    /// Selected blob avatar (0 = none yet) in the New bot dialog.
    pub(super) new_avatar: usize,
    /// Import bot dialog open and selected source.
    pub(super) import_open: bool,
    pub(super) import_source: usize,
    /// Share bot dialog open and options.
    pub(super) share_open: bool,
    pub(super) share_active: bool,
    pub(super) share_memory: bool,
    pub(super) share_skills: bool,
    pub(super) share_copied: bool,
    /// Sidebar Bots section collapsed and empty-state dismissed.
    pub(super) collapsed: bool,
    pub(super) empty_dismissed: bool,
    /// Conversation summaries behind the sidebar rows.
    pub(super) activity: activity::ActivityCache,
    /// Pixel scroll of the sidebar bot list.
    pub(super) sidebar_scroll: f32,
    /// Sidebar search open, and bot ids whose nested chats are expanded.
    pub(super) search_open: bool,
    pub(super) open_chats: Vec<String>,
    pub(crate) connector_open: Option<ConnectorKind>,
    /// The subpage of the open bot that is showing.
    pub(crate) page: BotPage,
    pub(super) room_store: RoomStore,
    pub(crate) rooms: Vec<GroupRoom>,
    pub(super) last_sweep: Option<Instant>,
    /// Set by the scene builders: show data-relative paths so renders are identical everywhere.
    pub(super) scene: bool,
    pub(super) last_poll: Option<Instant>,
    pub(super) fingerprint: u64,
    /// Last seen `(events, access requests)` per bot for notification edge detection.
    pub(super) notify_marks: std::collections::HashMap<String, (usize, usize)>,
    pub(super) prefs_path: PathBuf,
    /// Last failed store write, reported on the next tick.
    pub(super) save_error: Option<String>,
}

impl std::fmt::Debug for BotsUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BotsUi")
            .field("bots", &self.bots.len())
            .finish_non_exhaustive()
    }
}
