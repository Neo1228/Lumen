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
    pub fn is_sibling(&self) -> bool {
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

#[cfg(test)]
mod tests {
    use super::{Placement, normalize_dir};
    use std::path::Path;

    fn place(dir: &str, per_project: bool) -> Placement {
        Placement {
            dir: dir.to_owned(),
            per_project,
        }
    }

    #[test]
    fn empty_folder_keeps_the_sibling_layout() {
        let root = Path::new("/work/app");
        assert_eq!(
            Placement::default().destination(root, "fix", None),
            Some(Path::new("/work/app-fix").to_path_buf())
        );
    }

    #[test]
    fn absolute_folder_nests_per_project_or_flat() {
        let root = Path::new("/work/app");
        assert_eq!(
            place("/shared", true).destination(root, "fix", None),
            Some(Path::new("/shared/app/fix").to_path_buf())
        );
        assert_eq!(
            place("/shared", false).destination(root, "fix", None),
            Some(Path::new("/shared/app-fix").to_path_buf())
        );
    }

    #[test]
    fn relative_folder_sits_inside_the_repository() {
        let root = Path::new("/work/app");
        assert_eq!(
            place(".lumen/worktrees", false).destination(root, "fix", None),
            Some(Path::new("/work/app/.lumen/worktrees/fix").to_path_buf())
        );
        assert!(
            place("../up", true)
                .destination(root, "fix", None)
                .is_none()
        );
        assert!(place(".lumen/worktrees", true).is_relative(None));
    }

    #[test]
    fn tilde_expands_to_the_home_directory() {
        let root = Path::new("/work/app");
        let home = Path::new("/home/me");
        assert_eq!(
            place("~/trees", true).destination(root, "fix", Some(home)),
            Some(Path::new("/home/me/trees/app/fix").to_path_buf())
        );
        assert_eq!(place("~/trees", true).base(None), None);
    }

    #[test]
    fn names_with_separators_are_refused() {
        let root = Path::new("/work/app");
        for bad in ["", "..", "a/b", "a\\b"] {
            assert!(Placement::default().destination(root, bad, None).is_none());
        }
    }

    #[test]
    fn typed_folder_text_is_cleaned() {
        assert_eq!(normalize_dir("  ~/a/b//  ").as_deref(), Some("~/a/b"));
        assert_eq!(normalize_dir("/").as_deref(), Some("/"));
        assert_eq!(normalize_dir("").as_deref(), Some(""));
        assert_eq!(normalize_dir("a\u{7}b"), None);
    }
}
