//! What was last handled in each Discord channel, so that messages sent while Lumen was away
//! are fetched after it reconnects.
//!
//! A successful Resume replays the missed events
//! (<https://discord.com/developers/docs/events/gateway#resuming>); a new session (`READY`) does
//! not, so the channels seen before are read through REST
//! (<https://discord.com/developers/docs/resources/message#get-channel-messages>). Message ids
//! are snowflakes: they grow with time and hold the creation time
//! (<https://discord.com/developers/docs/reference#snowflakes>). All accessed 2026-12-29.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Delivery, Inbound, deliver, hold_position};

const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;
/// Older messages are not fetched.
const MAX_AGE: Duration = Duration::from_secs(24 * 3600);
/// The page limit of the endpoint.
pub(super) const PAGE: usize = 100;
/// Most pages of one channel that are delivered, newest first.
pub(super) const MAX_PAGES: usize = 5;
/// Handled ids remembered per channel; more than one page, so a fetched message that the
/// gateway also dispatches is recognised.
const RECENT_CAP: usize = 128;
/// The same while a channel has a gap: what was handled above it must not run again when the
/// gap is read.
const GAP_RECENT_CAP: usize = 1_000;
/// Most channels remembered; the longest quiet ones are forgotten first.
const CHANNEL_CAP: usize = 500;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Channel {
    /// Newest handled message id.
    last: String,
    /// A server channel: REST messages do not say so themselves.
    #[serde(default)]
    guild: bool,
    #[serde(default)]
    recent: Vec<String>,
    /// Set while the channel could not be listed: read from here, not from `last`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gap: Option<String>,
}

type Channels = BTreeMap<String, Channel>;

/// A channel still to be read after a `READY`.
#[derive(Debug)]
pub(super) struct Pending {
    pub(super) channel: String,
    pub(super) guild: bool,
    /// The saved position: everything newer is still wanted.
    pub(super) stored: u64,
    /// [`Self::stored`], or the age limit when that is newer.
    pub(super) after: u64,
    /// Ids handled already.
    pub(super) done: Vec<String>,
}

/// The reading still to do on the current session. It outlives a reconnect.
#[derive(Default)]
pub(super) struct CatchUp {
    pub(super) pending: VecDeque<Pending>,
    /// Live messages that arrived meanwhile, handled after the older ones.
    pub(super) held: VecDeque<Value>,
}

impl CatchUp {
    pub(super) fn busy(&self) -> bool {
        !self.pending.is_empty() || !self.held.is_empty()
    }
}

pub(super) fn snowflake(id: &str) -> u64 {
    id.parse().unwrap_or(0)
}

/// The smallest id a message no older than [`MAX_AGE`] can have.
fn oldest_wanted() -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let millis = u64::try_from(now.saturating_sub(MAX_AGE).as_millis()).unwrap_or(u64::MAX);
    millis.saturating_sub(DISCORD_EPOCH_MS) << 22
}

/// The saved positions; kept in memory when there is no state folder.
pub(super) struct Positions {
    path: Option<PathBuf>,
    memory: Channels,
}

impl Positions {
    pub(super) fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            memory: Channels::new(),
        }
    }

    fn load(&self) -> Channels {
        match &self.path {
            Some(path) => std::fs::read_to_string(path)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default(),
            None => self.memory.clone(),
        }
    }

    fn save(&mut self, channels: Channels) {
        if let Some(path) = &self.path {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(text) = serde_json::to_string(&channels) {
                let _ = lumen_core::fsutil::write_atomic(path, text);
            }
        }
        self.memory = channels;
    }

    /// Every channel seen before, to be read from where it was left.
    pub(super) fn pending(&self) -> VecDeque<Pending> {
        let oldest = oldest_wanted();
        self.load()
            .into_iter()
            .map(|(channel, seen)| {
                let stored = snowflake(seen.gap.as_ref().unwrap_or(&seen.last));
                Pending {
                    channel,
                    guild: seen.guild,
                    stored,
                    after: stored.max(oldest),
                    done: seen.recent,
                }
            })
            .collect()
    }

    /// Remember that `channel` could not be listed from `from` on (`Some`), or that it has been
    /// read (`None`).
    pub(super) fn set_gap(&mut self, channel: &str, from: Option<u64>, stop: &AtomicBool) {
        let Some(_hold) = hold_position(self.path.as_deref(), stop) else {
            return;
        };
        let mut channels = self.load();
        let Some(seen) = channels.get_mut(channel) else {
            return;
        };
        let gap = from.map(|id| id.to_string());
        if seen.gap == gap {
            return;
        }
        seen.gap = gap;
        trim_recent(seen);
        self.save(channels);
    }

    /// Hand `message` (the addressed form of message `id`, when there is one) to the bot unless
    /// it was handled already, then remember it. `false` when the bot did not take it: the
    /// connector must stop, and the position stays.
    pub(super) fn pass(
        &mut self,
        channel: &str,
        id: &str,
        guild: bool,
        message: Option<Inbound>,
        inbox: &Sender<Delivery>,
        stop: &AtomicBool,
    ) -> bool {
        let Some(_hold) = hold_position(self.path.as_deref(), stop) else {
            return false;
        };
        let mut channels = self.load();
        if channels
            .get(channel)
            .is_some_and(|seen| seen.recent.iter().any(|done| done == id))
        {
            return true;
        }
        if let Some(message) = message
            && !deliver(inbox, message)
        {
            return false;
        }
        if channel.is_empty() || snowflake(id) == 0 {
            return true;
        }
        let seen = channels.entry(channel.to_owned()).or_default();
        if snowflake(id) > snowflake(&seen.last) {
            id.clone_into(&mut seen.last);
        }
        seen.guild = guild;
        seen.recent.push(id.to_owned());
        trim_recent(seen);
        while channels.len() > CHANNEL_CAP {
            let Some(quietest) = channels
                .iter()
                .min_by_key(|(_, seen)| snowflake(&seen.last))
                .map(|(channel, _)| channel.clone())
            else {
                break;
            };
            channels.remove(&quietest);
        }
        self.save(channels);
        true
    }
}

/// Forget the oldest handled ids beyond the cap.
fn trim_recent(seen: &mut Channel) {
    let cap = if seen.gap.is_some() {
        GAP_RECENT_CAP
    } else {
        RECENT_CAP
    };
    if seen.recent.len() > cap {
        seen.recent.sort_by_key(|id| snowflake(id));
        seen.recent.drain(..seen.recent.len() - cap);
    }
}
