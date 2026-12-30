//! The computer-use stop sentinel: while the file exists, every agent process
//! sharing the data directory refuses desktop actions.

use std::path::{Path, PathBuf};

/// Sentinel file under the data directory.
pub const KILL_SWITCH_FILE: &str = "computer-kill-switch";

/// Path of the sentinel file.
#[must_use]
pub fn kill_switch_path(data_dir: &Path) -> PathBuf {
    data_dir.join(KILL_SWITCH_FILE)
}

/// Engage the kill switch for every agent process sharing `data_dir`.
///
/// # Errors
/// When the sentinel cannot be written.
pub fn engage_kill_switch(data_dir: &Path) -> Result<(), String> {
    crate::fs_atomic::write_private_with_parents(&kill_switch_path(data_dir), b"engaged\n")
        .map_err(|err| format!("kill switch dir: {err}"))
}
