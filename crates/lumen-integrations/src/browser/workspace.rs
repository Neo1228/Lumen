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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::tests::temp_dir;

    #[test]
    fn profile_dir_is_stable_and_workspace_scoped() -> Result<(), String> {
        let tmp = temp_dir("profile")?;
        let workspace_a = tmp.join("alpha");
        let workspace_b = tmp.join("beta");
        fs::create_dir_all(&workspace_a).map_err(|err| err.to_string())?;
        fs::create_dir_all(&workspace_b).map_err(|err| err.to_string())?;
        let data = tmp.join("data");
        let first = profile_dir_for(&workspace_a, &data);
        let second = profile_dir_for(&workspace_a, &data);
        let other = profile_dir_for(&workspace_b, &data);
        assert_eq!(first, second);
        assert_ne!(first, other);
        assert!(first.starts_with(data.join("browser-profiles")));
        let hash = workspace_hash(&workspace_a);
        assert_eq!(hash.len(), 16);
        assert!(hash.chars().all(|ch| ch.is_ascii_hexdigit()));
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn key_resolves_relative_and_missing_paths_without_failing() {
        let key = workspace_key(Path::new("definitely/not/here"));
        assert!(key.ends_with("definitely/not/here"), "{key}");
        assert!(!key.contains('\\'));
    }
}
