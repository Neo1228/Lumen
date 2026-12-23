//! Workspace identity: canonical key and the per-workspace profile directory.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether new browser launches share one profile directory (Settings > Browser > Profile for
/// new tabs: "Share the Default profile") instead of one per workspace.
static SHARED_PROFILE: AtomicBool = AtomicBool::new(false);

/// Choose the profile layout for browsers launched from now on. A browser that is already
/// running keeps the profile it started with.
pub fn set_shared_profile(shared: bool) {
    SHARED_PROFILE.store(shared, Ordering::Relaxed);
}

/// Whether launches currently share the Default profile.
#[must_use]
pub fn shared_profile() -> bool {
    SHARED_PROFILE.load(Ordering::Relaxed)
}

pub(super) fn canonical_workspace(workspace: &Path) -> PathBuf {
    if let Ok(canonical) = lumen_common::paths::canonicalize(workspace) {
        return canonical;
    }
    if workspace.is_absolute() {
        workspace.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(workspace)
    } else {
        workspace.to_path_buf()
    }
}

/// Stable store key: canonical path with `/` separators.
pub(super) fn workspace_key(workspace: &Path) -> String {
    canonical_workspace(workspace)
        .to_string_lossy()
        .replace('\\', "/")
}

fn workspace_hash(workspace: &Path) -> String {
    format!(
        "{:016x}",
        lumen_core::textutil::fnv1a64(workspace_key(workspace).as_bytes())
    )
}

/// Workspace-scoped profile dir under `data_dir/browser-profiles/<stable hash>`.
pub fn profile_dir_for(workspace: &Path, data_dir: &Path) -> PathBuf {
    let root = data_dir.join("browser-profiles");
    if shared_profile() {
        return root.join(DEFAULT_PROFILE_DIR);
    }
    root.join(workspace_hash(workspace))
}

/// Directory name of the profile every workspace shares in shared mode.
const DEFAULT_PROFILE_DIR: &str = "default";
