//! Where a new worktree is created: next to its repository (the default), under a relative
//! folder of the repository, or under one shared absolute folder with or without a folder per
//! project. The setting behind Settings > General > Workspace folder.

use std::path::{Path, PathBuf};

/// Longest folder setting accepted, in bytes.
const MAX_DIR_BYTES: usize = 4096;

/// The worktree location setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Folder text as typed (`~` expands to the home directory); empty means next to the repository.
    pub dir: String,
    /// Absolute folders only: put each project's worktrees in a repository-named subfolder.
    pub per_project: bool,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            dir: String::new(),
            per_project: true,
        }
    }
}

/// Clean up typed folder text: trimmed, trailing separators dropped. `None` when it holds a
/// control character or is longer than 4096 bytes.
#[must_use]
pub fn normalize_dir(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.len() > MAX_DIR_BYTES || trimmed.chars().any(char::is_control) {
        return None;
    }
    let stripped = trimmed.trim_end_matches(['/', '\\']);
    Some(if stripped.is_empty() && !trimmed.is_empty() {
        // A bare root stays a root.
        trimmed[..1].to_owned()
    } else {
        stripped.to_owned()
    })
}

/// The placement saved in `general.json` of the data directory; the default layout when the file
/// is missing or unreadable.
#[must_use]
pub fn load(data_dir: &Path) -> Placement {
    let Ok(text) = std::fs::read_to_string(data_dir.join("general.json")) else {
        return Placement::default();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Placement::default();
    };
    let dir = value
        .get("workspace_dir")
        .and_then(serde_json::Value::as_str)
        .and_then(normalize_dir)
        .unwrap_or_default();
    let per_project = value
        .get("nest_workspaces")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    Placement { dir, per_project }
}

impl Placement {
    /// Whether worktrees go beside the repository (no folder set).
    #[must_use]
    pub(crate) fn is_sibling(&self) -> bool {
        self.dir.trim().is_empty()
    }

    /// The folder with `~` expanded; `None` for the sibling layout.
    #[must_use]
    pub fn base(&self, home: Option<&Path>) -> Option<PathBuf> {
        let dir = self.dir.trim();
        if dir.is_empty() {
            return None;
        }
        if dir == "~" {
            return home.map(Path::to_path_buf);
        }
        if let Some(rest) = dir.strip_prefix("~/").or_else(|| dir.strip_prefix("~\\")) {
            return home.map(|home| home.join(rest));
        }
        Some(PathBuf::from(dir))
    }

    /// Whether the folder lives inside the repository (a relative path).
    #[must_use]
    pub fn is_relative(&self, home: Option<&Path>) -> bool {
        self.base(home).is_some_and(|base| base.is_relative())
    }

    /// Where the worktree `name` of the repository at `root` goes. `None` for a name that is
    /// not one plain path component or a root without a final component.
    #[must_use]
    pub fn destination(&self, root: &Path, name: &str, home: Option<&Path>) -> Option<PathBuf> {
        if name.is_empty()
            || name == ".."
            || name == "."
            || name.contains(['/', '\\'])
            || name.chars().any(char::is_control)
        {
            return None;
        }
        let Some(base) = self.base(home) else {
            return crate::worktree::sibling_destination(root, name);
        };
        if base.is_relative() {
            if base
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
            {
                return None;
            }
            return Some(root.join(base).join(name));
        }
        let repo = root.file_name()?.to_str()?;
        Some(if self.per_project {
            base.join(repo).join(name)
        } else {
            base.join(format!("{repo}-{name}"))
        })
    }
}
