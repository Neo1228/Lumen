//! Messages a bot has taken but not started yet. Their services were already told they arrived,
//! so they are stored until their run starts and a restart of the bot does not lose them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::connector::Inbound;

/// A stored message is not started after this long: Telegram, too, drops unread updates after
/// 24 hours.
pub(crate) const MAX_AGE_SECS: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Waiting {
    pub message: Inbound,
    /// When it was queued, in seconds since the Unix epoch.
    pub at: u64,
}

pub(crate) fn path(state_dir: &Path, bot_id: &str) -> PathBuf {
    state_dir.join(format!("queue-{bot_id}.json"))
}

pub(crate) fn load(path: &Path) -> Vec<Waiting> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(crate) fn save(path: &Path, waiting: &[&Waiting]) -> std::io::Result<()> {
    if waiting.is_empty() {
        return match std::fs::remove_file(path) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        };
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string(waiting).map_err(std::io::Error::other)?;
    lumen_core::fsutil::write_atomic(path, text)
}
