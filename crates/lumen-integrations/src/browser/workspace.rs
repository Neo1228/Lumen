//! Workspace identity: canonical key and the per-workspace profile directory.

use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn canonical_workspace(workspace: &Path) -> PathBuf {
    if let Ok(canonical) = fs::canonicalize(workspace) {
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
    data_dir
        .join("browser-profiles")
        .join(workspace_hash(workspace))
}
