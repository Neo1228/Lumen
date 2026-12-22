//! Emulator switches and the per-worktree session record, shared by the app and the CLI.
//!
//! The app writes [`EmulatorSettings`] to `emulator-settings.json` whenever the Mobile settings
//! change, because the `lumen` CLI runs as another process and cannot read the app's memory. The
//! session record (`emulator-state.json`) is written by whichever process attaches a device.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::model::{Backend, Session};

/// File under the data directory holding [`EmulatorSettings`].
pub const SETTINGS_FILE: &str = "emulator-settings.json";
const STATE_FILE: &str = "emulator-state.json";
const MAX_BYTES: u64 = 64 * 1024;
const MAX_RECENT: usize = 20;

/// Which device an attach without a device name picks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OpeningMode {
    /// The device used last (the default).
    #[default]
    LastUsed,
    /// Nothing is chosen for the caller; a device must be named.
    Ask,
    /// The default device from settings.
    Specific,
}

impl OpeningMode {
    /// Settings index: 0 last used, 1 ask every time, 2 specific device.
    #[must_use]
    pub const fn from_index(index: u8) -> Self {
        match index {
            1 => Self::Ask,
            2 => Self::Specific,
            _ => Self::LastUsed,
        }
    }
}

/// What the Mobile settings pane controls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmulatorSettings {
    /// Emulator commands run. When false no `adb` or `simctl` process is started at all.
    pub enabled: bool,
    pub opening: OpeningMode,
    /// Simulator UDID, adb serial or AVD name used by [`OpeningMode::Specific`].
    pub default_device: String,
}

impl Default for EmulatorSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            opening: OpeningMode::LastUsed,
            default_device: String::new(),
        }
    }
}

impl EmulatorSettings {
    /// Settings file for `data_dir`.
    #[must_use]
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(SETTINGS_FILE)
    }

    /// The saved settings; defaults when the file is absent or unreadable.
    #[must_use]
    pub fn load(data_dir: &Path) -> Self {
        read_json(&Self::path(data_dir)).unwrap_or_default()
    }

    /// Write the settings atomically with owner-only permissions.
    ///
    /// # Errors
    /// Returns the I/O error text.
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        write_json(&Self::path(data_dir), self)
    }
}

/// A device that was attached before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Recent {
    pub(super) backend: Backend,
    /// UDID or AVD name (a serial is not stable across boots).
    pub(super) id: String,
    pub(super) name: String,
}

/// `emulator-state.json`: which device each worktree controls, and recent devices.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct StateFile {
    pub(super) sessions: BTreeMap<String, Session>,
    pub(super) recent: Vec<Recent>,
}

impl StateFile {
    pub(super) fn load(data_dir: &Path) -> Self {
        read_json(&data_dir.join(STATE_FILE)).unwrap_or_default()
    }

    pub(super) fn save(&self, data_dir: &Path) -> Result<(), String> {
        write_json(&data_dir.join(STATE_FILE), self)
    }

    pub(super) fn session(&self, worktree: &str) -> Option<&Session> {
        self.sessions.get(worktree)
    }

    pub(super) fn set_session(&mut self, worktree: &str, session: Session) {
        self.sessions.insert(worktree.to_owned(), session);
    }

    /// Forget every worktree session that points at `device`.
    pub(super) fn drop_device(&mut self, device: &str) {
        self.sessions.retain(|_, session| session.device != device);
    }

    pub(super) fn remember(&mut self, recent: Recent) {
        self.recent
            .retain(|item| item.backend != recent.backend || item.id != recent.id);
        self.recent.insert(0, recent);
        self.recent.truncate(MAX_RECENT);
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.len() > MAX_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(path, text.as_bytes()).map_err(|err| err.to_string())
}
