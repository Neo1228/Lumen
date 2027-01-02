//! What the workspace list remembers between runs: how it groups and sorts, which repositories are
//! collapsed and which worktrees sleep or are archived. One small JSON file in the data dir.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lumen_core::fsutil::SharedFile;
use serde::{Deserialize, Serialize};

use super::list::{GroupBy, SortBy, ViewFilter};
use lumen_integrations::links::attach::WorkspaceLink;

const FILE: &str = "workspace-nav.json";
/// A file bigger than this is not ours; it is ignored instead of read whole.
const MAX_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Prefs {
    #[serde(default)]
    pub(crate) group_by: GroupBy,
    #[serde(default)]
    pub(crate) sort: SortBy,
    #[serde(default)]
    pub(crate) view: ViewFilter,
    /// Repository roots whose group is folded.
    #[serde(default)]
    pub(crate) collapsed: BTreeSet<String>,
    /// Worktrees that sleep: dimmed and out of the default list.
    #[serde(default)]
    pub(crate) sleeping: BTreeSet<String>,
    /// Worktrees put away: only the Archived view lists them.
    #[serde(default)]
    pub(crate) archived: BTreeSet<String>,
    /// User titles for worktrees (inline rename); missing or empty uses the folder name.
    #[serde(default)]
    pub(crate) titles: BTreeMap<String, String>,
    /// Sidebar sections folded by the user (`agents`, `activity`, `projects`, `sessions`).
    #[serde(default)]
    pub(crate) collapsed_sections: BTreeSet<String>,
    /// Worktree paths in the order the user dragged them (manual sort).
    #[serde(default)]
    pub(crate) order: Vec<String>,
    /// Worktrees pinned to the top of their list.
    #[serde(default)]
    pub(crate) pinned: BTreeSet<String>,
    /// Accent colour of a worktree (`#rrggbb`), set in Edit Details.
    #[serde(default)]
    pub(crate) colors: BTreeMap<String, String>,
    /// Free notes of a worktree, set in Edit Details.
    #[serde(default)]
    pub(crate) notes: BTreeMap<String, String>,
    /// Reviews and tasks attached to a worktree, set in Edit Details.
    #[serde(default)]
    pub(crate) links: BTreeMap<String, Vec<WorkspaceLink>>,
    /// The open pull request last seen for a worktree path, to notice when it ends.
    #[serde(default)]
    pub(crate) pr_seen: BTreeMap<String, u64>,
    /// Repository roots where the new-workspace dialog's "fetch first" switch was turned off.
    #[serde(default)]
    pub(crate) fetch_off: BTreeSet<String>,
    /// The Onboarding checklist row hidden from the sidebar.
    #[serde(default)]
    pub(crate) checklist_hidden: bool,
    /// Repository roots in the order the user arranged the projects; empty keeps the default
    /// order (the open project first, then by name).
    #[serde(default)]
    pub(crate) project_order: Vec<String>,
    /// Child worktrees are folded away: the list shows top-level rows only.
    #[serde(default)]
    pub(crate) hide_children: bool,
    /// Child worktree path to its parent worktree path (Parent & Children).
    #[serde(default)]
    pub(crate) parents: BTreeMap<String, String>,
    /// Repository roots the user removed from the sidebar (Remove Project); the repository and
    /// its worktrees stay on disk.
    #[serde(default)]
    pub(crate) removed_projects: BTreeSet<String>,
    /// Folders the user opened as projects. A git checkout is found by the scan itself; this
    /// keeps a plain folder listed too.
    #[serde(default)]
    pub(crate) folders: BTreeSet<String>,
    /// What a newer build stored and this one does not know.
    #[serde(flatten)]
    pub(crate) extra: lumen_core::lenient::Extra,
    /// What this window last read or wrote, so that a save keeps other windows' changes.
    #[serde(skip)]
    file: SharedFile,
}

/// A top-level sidebar section that folds: its header stays, its rows hide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarSection {
    Agents,
    Activity,
    Projects,
    Sessions,
}

impl SidebarSection {
    /// Stable key stored in the preferences file.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Agents => "agents",
            Self::Activity => "activity",
            Self::Projects => "projects",
            Self::Sessions => "sessions",
        }
    }
}

fn file(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// The saved preferences; defaults when there is no file or it cannot be read.
pub(crate) fn load(dir: &Path) -> Prefs {
    let path = file(dir);
    let mut prefs: Prefs = lumen_common::store_file::load_json_capped(&path, MAX_BYTES);
    prefs.file = SharedFile::read(&path, &prefs);
    prefs
}

/// Write the preferences, keeping what other windows changed; the error is the message to show.
pub(crate) fn save(dir: &Path, prefs: &mut Prefs) -> Result<(), String> {
    let mut shared = std::mem::take(&mut prefs.file);
    let saved = shared.save(&file(dir), MAX_BYTES, prefs, |text| {
        serde_json::from_str(text).ok()
    });
    prefs.file = shared;
    saved.map_err(|err| err.to_string())
}

/// Whether a workspace is sleeping or archived (hidden from the active list).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HiddenKind {
    Sleeping,
    Archived,
}

impl HiddenKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sleeping => "sleeping",
            Self::Archived => "archived",
        }
    }
}

fn canonical_key(workspace: &Path) -> String {
    let canonical =
        lumen_common::paths::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    canonical.to_string_lossy().into_owned()
}

/// How `workspace` is hidden in the workspace list saved under `data_dir`.
#[must_use]
pub fn hidden_kind_for(data_dir: &Path, workspace: &Path) -> Option<HiddenKind> {
    let key = canonical_key(workspace);
    let prefs = load(data_dir);
    if prefs.archived.contains(&key) {
        Some(HiddenKind::Archived)
    } else if prefs.sleeping.contains(&key) {
        Some(HiddenKind::Sleeping)
    } else {
        None
    }
}

/// Hide `workspace` as sleeping/archived, or clear both marks with `None`.
///
/// # Errors
///
/// Returns the message when the preference file cannot be written.
pub fn set_hidden_kind(
    data_dir: &Path,
    workspace: &Path,
    kind: Option<HiddenKind>,
) -> Result<(), String> {
    let key = canonical_key(workspace);
    let mut prefs = load(data_dir);
    prefs.sleeping.remove(&key);
    prefs.archived.remove(&key);
    match kind {
        Some(HiddenKind::Sleeping) => {
            prefs.sleeping.insert(key);
        }
        Some(HiddenKind::Archived) => {
            prefs.archived.insert(key);
        }
        None => {}
    }
    save(data_dir, &mut prefs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip_and_tolerate_garbage() {
        // A test folder: the store broken here is not another test's state's to report.
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-nav", "prefs");
        let mut prefs = Prefs {
            sort: SortBy::Name,
            ..Prefs::default()
        };
        prefs.collapsed.insert("/work/repo".to_owned());
        assert_eq!(save(&dir, &mut prefs), Ok(()));
        assert_eq!(load(&dir), prefs);
        assert!(std::fs::write(file(&dir), "{not json").is_ok());
        assert_eq!(load(&dir), Prefs::default());
    }

    #[test]
    fn unreadable_preferences_are_kept_aside() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-prefs", "corrupt");
        let path = file(&dir);
        let _ = std::fs::write(&path, "not json");
        let _ = load(&dir);
        let kept = std::fs::read_to_string(lumen_core::fsutil::corrupt_copy_path(&path));
        assert_eq!(kept.ok().as_deref(), Some("not json"));
    }
}
