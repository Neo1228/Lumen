//! Opt-in preferences for reading local agent stores. Nothing is uploaded; the file only records
//! which sources the user enabled and whether rate-limit polling is on.

use std::fs;
#[cfg(unix)]
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::model::SourcePrefs;

/// File name under the Lumen data directory.
pub const PREFS_FILE: &str = "agent-history.json";

/// Path of the preferences file for a data directory.
pub fn prefs_path(data_dir: &Path) -> PathBuf {
    data_dir.join(PREFS_FILE)
}

/// Load preferences; missing or damaged files mean every source is off.
pub fn load_prefs(data_dir: &Path) -> SourcePrefs {
    let Ok(text) = fs::read_to_string(prefs_path(data_dir)) else {
        return SourcePrefs::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Save preferences atomically with owner-only permissions.
pub fn save_prefs(data_dir: &Path, prefs: &SourcePrefs) -> std::io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let body = serde_json::to_vec_pretty(prefs)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    write_private(&prefs_path(data_dir), &body)
}

/// Write bytes to `path` atomically with mode 0600 on Unix.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("tmp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        fs::write(&temp, bytes)?;
    }
    fs::rename(temp, path)
}
