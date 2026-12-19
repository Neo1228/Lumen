//! Tool switches shared by the agent runtime and the settings pane.
//!
//! Stored in `agent-tools.json` under the data directory: agent browser use (default on),
//! computer use (default off), per-action approval and the kill-switch chord. The kill
//! switch is a sentinel file checked before every desktop action, plus an environment override.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File under the data directory holding [`ToolSettings`].
pub const SETTINGS_FILE: &str = "agent-tools.json";
/// Sentinel file under the data directory that blocks all computer-use actions while present.
pub const KILL_SWITCH_FILE: &str = "computer-kill-switch";
/// Environment variable that engages the kill switch (`1`, `true`, `on`).
pub const KILL_SWITCH_ENV: &str = "LUMEN_COMPUTER_KILL_SWITCH";
/// Default kill-switch chord shown in settings.
pub const DEFAULT_KILL_CHORD: &str = "cmd+shift+.";
/// Maximum settings file size read (bytes).
const MAX_BYTES: u64 = 16 * 1024;

/// Switches read by the native agent tools and written by settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolSettings {
    /// Let agents drive the workspace browser through CDP.
    pub browser_use: bool,
    /// Let agents control the desktop through helper processes.
    pub computer_use: bool,
    /// Ask for approval before every mutating desktop action.
    pub computer_ask_each_action: bool,
    /// Chord that engages the kill switch inside Lumen.
    pub computer_kill_chord: String,
}

impl Default for ToolSettings {
    fn default() -> Self {
        Self {
            browser_use: true,
            computer_use: false,
            computer_ask_each_action: true,
            computer_kill_chord: DEFAULT_KILL_CHORD.to_owned(),
        }
    }
}

impl ToolSettings {
    /// Path of the settings file for `data_dir`.
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(SETTINGS_FILE)
    }

    /// Load settings, falling back to defaults when the file is absent or unreadable.
    #[must_use]
    pub fn load(data_dir: &Path) -> Self {
        let path = Self::path(data_dir);
        let Ok(metadata) = fs::metadata(&path) else {
            return Self::default();
        };
        if metadata.len() > MAX_BYTES {
            return Self::default();
        }
        fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .map(Self::sanitized)
            .unwrap_or_default()
    }

    fn sanitized(mut self) -> Self {
        if self.computer_kill_chord.trim().is_empty() {
            self.computer_kill_chord = DEFAULT_KILL_CHORD.to_owned();
        }
        self
    }

    /// Write settings atomically with owner-only permissions.
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(data_dir).map_err(|err| format!("settings dir: {err}"))?;
        let text = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        write_private(&Self::path(data_dir), text.as_bytes())
    }
}

/// Write `bytes` to `path` atomically with `0600` permissions on Unix.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "target has no parent directory".to_owned())?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let tmp = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&tmp)
        .map_err(|err| format!("open {}: {err}", tmp.display()))?;
    file.write_all(bytes)
        .map_err(|err| format!("write {}: {err}", tmp.display()))?;
    file.flush()
        .map_err(|err| format!("flush {}: {err}", tmp.display()))?;
    drop(file);
    fs::rename(&tmp, path).map_err(|err| format!("rename {}: {err}", path.display()))
}

/// Path of the kill-switch sentinel file.
pub fn kill_switch_path(data_dir: &Path) -> PathBuf {
    data_dir.join(KILL_SWITCH_FILE)
}

/// True while the kill switch blocks computer use.
#[must_use]
pub fn kill_switch_engaged(data_dir: &Path) -> bool {
    if std::env::var(KILL_SWITCH_ENV).ok().is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        )
    }) {
        return true;
    }
    kill_switch_path(data_dir).exists()
}

/// Engage the kill switch for every agent process sharing `data_dir`.
pub fn engage_kill_switch(data_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|err| format!("kill switch dir: {err}"))?;
    write_private(&kill_switch_path(data_dir), b"engaged\n")
}

/// Release the kill switch so computer-use tools can run again.
pub fn release_kill_switch(data_dir: &Path) -> Result<(), String> {
    match fs::remove_file(kill_switch_path(data_dir)) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("release kill switch: {err}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp(label: &str) -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "lumen-computer-{label}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn settings_round_trip_and_defaults() {
        let dir = temp("settings");
        assert_eq!(ToolSettings::load(&dir), ToolSettings::default());
        assert!(ToolSettings::default().browser_use);
        assert!(!ToolSettings::default().computer_use);
        let custom = ToolSettings {
            browser_use: false,
            computer_use: true,
            computer_ask_each_action: false,
            computer_kill_chord: "esc".to_owned(),
        };
        custom.save(&dir).expect("save");
        assert_eq!(ToolSettings::load(&dir), custom);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(ToolSettings::path(&dir))
                .expect("meta")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn kill_switch_sentinel_engages_and_releases() {
        let dir = temp("kill");
        assert!(!kill_switch_engaged(&dir));
        engage_kill_switch(&dir).expect("engage");
        assert!(kill_switch_engaged(&dir));
        release_kill_switch(&dir).expect("release");
        assert!(!kill_switch_engaged(&dir));
        fs::remove_dir_all(&dir).ok();
    }
}
