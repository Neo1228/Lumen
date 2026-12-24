//! Chat connectors. Each one speaks its service's own protocol directly: Telegram long polling,
//! Slack Socket Mode, the Discord Gateway and the Lark/Feishu long connection. A connector runs on its own thread, turns incoming
//! messages into [`Inbound`] values on a channel, and posts replies through a [`Poster`].

mod discord;
mod imessage;
mod lark;
#[doc(hidden)]
pub mod lark_pb;
pub(crate) mod net;
mod slack;
mod split;
mod telegram;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::model::{ConnectorConfig, ConnectorKind};
use crate::secrets::{SERVICE, SecretStore, account};

pub use imessage::canonical_address;
pub use net::{ConnectorError, validate_endpoint, validate_socket_url};
pub use split::{Streamer, split_message};

/// One attachment on an incoming message (photo, document, voice, audio, video).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Media {
    /// Provider kind (`photo`, `document`, `voice`, `audio`, `video`, `animation`, `video_note`).
    pub kind: String,
    /// Provider file id.
    pub file_id: String,
    /// Original file name when the service reports one.
    pub file_name: String,
    /// MIME type when known.
    pub mime: String,
    /// Local path the connector saved the file to (empty when not downloaded).
    pub local_path: String,
}

/// One message from a chat service, normalised.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inbound {
    pub kind: ConnectorKind,
    /// Chat, channel or conversation id.
    pub chat: String,
    pub user: String,
    pub user_name: String,
    /// Message text with the bot's own mention removed.
    pub text: String,
    pub message_id: String,
    /// Thread to reply in (Slack `thread_ts`), when there is one.
    pub thread: Option<String>,
    /// A one-to-one conversation with the bot.
    pub direct: bool,
    /// The message addresses the bot (mention or reply to it).
    pub mentioned: bool,
    /// Attachments, already downloaded to local files where the connector supports it.
    pub media: Vec<Media>,
}

impl Inbound {
    /// The conversation key: one chat history per chat and thread.
    #[must_use]
    pub fn conversation(&self) -> String {
        match &self.thread {
            Some(thread) => format!("{}-{}-{}", self.kind.slug(), self.chat, thread),
            None => format!("{}-{}", self.kind.slug(), self.chat),
        }
    }
}

/// Where a connector stands.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ConnectorStatus {
    #[default]
    Stopped,
    Connecting,
    /// Connected; the text names the account (`@name`, workspace, bot user).
    Connected(String),
    /// Stopped by an error the owner has to fix (bad token, missing intent).
    Failed(String),
    /// Temporarily down; the connector keeps retrying.
    Retrying(String),
}

impl ConnectorStatus {
    /// Whether messages can flow.
    #[must_use]
    pub const fn is_connected(&self) -> bool {
        matches!(self, Self::Connected(_))
    }
}

/// Sends a reply into a chat.
pub trait Poster: Send + Sync + std::fmt::Debug {
    /// Download the attachments of `message`. Called only once the sender has been admitted.
    fn fetch_media(&self, _message: &mut Inbound) {}

    /// Post `text` (already within the service's length limit).
    ///
    /// # Errors
    /// Fails when the service refuses or cannot be reached.
    fn post(
        &self,
        chat: &str,
        thread: Option<&str>,
        reply_to: Option<&str>,
        text: &str,
    ) -> Result<(), ConnectorError>;
}

/// Shared status cell a connector thread updates.
pub type StatusCell = Arc<Mutex<ConnectorStatus>>;

pub(crate) fn set_status(cell: &StatusCell, status: ConnectorStatus) {
    if let Ok(mut guard) = cell.lock() {
        *guard = status;
    }
}

/// What a connector thread needs to run.
#[derive(Clone)]
pub struct ConnectorEnv {
    pub bot_id: String,
    pub config: ConnectorConfig,
    pub secrets: Arc<dyn SecretStore>,
    /// Folder for the connector's cursor (Telegram offset); `None` keeps it in memory.
    pub state_dir: Option<std::path::PathBuf>,
    /// Long-poll length for Telegram; shortened by tests.
    pub poll_secs: u64,
    /// The helper that sends iMessages (`osascript`); `None` uses the system one.
    pub sender: Option<std::path::PathBuf>,
}

impl std::fmt::Debug for ConnectorEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectorEnv")
            .field("bot_id", &self.bot_id)
            .field("kind", &self.config.kind)
            .finish_non_exhaustive()
    }
}

impl ConnectorEnv {
    /// A secret field of this connector (`None` when unset or blank).
    #[must_use]
    pub fn secret(&self, field: &str) -> Option<String> {
        let account = account(&self.bot_id, self.config.kind.slug(), field);
        self.secrets
            .get(SERVICE, &account)
            .ok()
            .flatten()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    /// The API base: the configured override or the real service.
    #[must_use]
    pub fn endpoint(&self, default: &str) -> String {
        let custom = self.config.endpoint.trim().trim_end_matches('/');
        if custom.is_empty() {
            default.to_owned()
        } else {
            custom.to_owned()
        }
    }
}

/// A running connector.
#[derive(Debug)]
pub struct ConnectorHandle {
    pub kind: ConnectorKind,
    status: StatusCell,
    stop: Arc<AtomicBool>,
    poster: Arc<dyn Poster>,
    thread: Option<JoinHandle<()>>,
}

/// How often a connector loop looks at its stop flag.
pub(crate) const STOP_SLICE: Duration = Duration::from_millis(200);

impl ConnectorHandle {
    /// Start the connector of `env.config.kind`; incoming messages go to `inbox`.
    #[must_use]
    pub fn start(env: ConnectorEnv, inbox: Sender<Inbound>) -> Self {
        let kind = env.config.kind;
        let status: StatusCell = Arc::new(Mutex::new(ConnectorStatus::Connecting));
        let stop = Arc::new(AtomicBool::new(false));
        let (poster, thread): (Arc<dyn Poster>, JoinHandle<()>) = match kind {
            ConnectorKind::Telegram => telegram::spawn(env, inbox, status.clone(), stop.clone()),
            ConnectorKind::Slack => slack::spawn(env, inbox, status.clone(), stop.clone()),
            ConnectorKind::Discord => discord::spawn(env, inbox, status.clone(), stop.clone()),
            ConnectorKind::IMessage => imessage::spawn(env, inbox, status.clone(), stop.clone()),
            ConnectorKind::Lark | ConnectorKind::Feishu => {
                lark::spawn(env, inbox, status.clone(), stop.clone())
            }
        };
        Self {
            kind,
            status,
            stop,
            poster,
            thread: Some(thread),
        }
    }

    /// The current status.
    #[must_use]
    pub fn status(&self) -> ConnectorStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// A shared view of the status, readable from other threads.
    #[must_use]
    pub fn status_cell(&self) -> StatusCell {
        self.status.clone()
    }

    /// The reply sender.
    #[must_use]
    pub fn poster(&self) -> Arc<dyn Poster> {
        self.poster.clone()
    }

    /// Ask the thread to stop; it ends within one poll or socket slice.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for ConnectorHandle {
    fn drop(&mut self) {
        self.stop();
        // Detach: a long poll in flight ends by itself and its result is discarded.
        drop(self.thread.take());
        set_status(&self.status, ConnectorStatus::Stopped);
    }
}

/// Sleep `total` in slices, returning early (`false`) when `stop` is set.
pub(crate) fn sleep_unless_stopped(total: Duration, stop: &AtomicBool) -> bool {
    let mut left = total;
    while !left.is_zero() {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        let slice = left.min(STOP_SLICE);
        std::thread::sleep(slice);
        left = left.saturating_sub(slice);
    }
    !stop.load(Ordering::SeqCst)
}

/// Exponential backoff: 1 s, 2 s, 4 s … capped at 30 s.
pub(crate) fn backoff(attempt: u32) -> Duration {
    Duration::from_secs((1u64 << attempt.min(5)).min(30))
}
