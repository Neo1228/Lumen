//! The change scope of the Changes list: everything (uncommitted work plus the commits since the
//! comparison base), only the uncommitted work, the last commit, one picked commit or a range of
//! commits. Scopes that name commits read their files from git on a worker thread; the diff of a
//! file in such a scope compares the same commits.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use super::ScmMenu;
use super::history::DepthRead;
use crate::State;
use crate::checkpoints::FileAction;
use lumen_git::diff::DiffSource;
use lumen_git::scm::git_text;
use lumen_git::scm::history::HistoryLoad;
use lumen_git::scm::{ScmArea, ScmEntry, ScmKind};
use lumen_git::scm::{parse_name_status, parse_numstat};

/// The object name of the empty tree: the left side of a range that starts at a root commit.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// Which changes the Changes list shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChangeScope {
    /// Staged, unstaged, untracked and the commits since the base.
    #[default]
    All,
    /// Staged, unstaged and untracked work only.
    Uncommitted,
    /// What the latest chat turn changed, from its checkpoint.
    LastTurn,
    /// What `HEAD` changed against its first parent.
    LastCommit,
    /// What one commit changed against its first parent.
    Commit(String),
    /// What the commits from `from` to `to` (both included) changed together.
    Range { from: String, to: String },
}

impl ChangeScope {
    /// Stable word for keys and tests.
    pub fn key(&self) -> String {
        match self {
            Self::All => "all".to_owned(),
            Self::Uncommitted => "uncommitted".to_owned(),
            Self::LastTurn => "turn".to_owned(),
            Self::LastCommit => "last".to_owned(),
            Self::Commit(id) => format!("commit:{id}"),
            Self::Range { from, to } => format!("range:{from}..{to}"),
        }
    }

    /// The scope reads its files from commits (the list shows one section of them).
    pub fn is_commits(&self) -> bool {
        matches!(
            self,
            Self::LastCommit | Self::Commit(_) | Self::Range { .. }
        )
    }

    /// The list is the scope's own file list, not the working tree.
    pub fn lists_own_files(&self) -> bool {
        self.is_commits() || *self == Self::LastTurn
    }
}

/// Length and modification time of a file when it was marked viewed (`None` when it is gone).
pub(crate) type ViewedStamp = Option<(u64, Option<std::time::SystemTime>)>;

/// The files of a commit scope, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeFiles {
    pub scope: ChangeScope,
    pub load: HistoryLoad,
    pub entries: Vec<ScmEntry>,
    /// The revision a range diff starts from (the parent of its first commit).
    pub from: Option<String>,
}

/// What a scope read found.
pub(crate) struct ScopeRead {
    pub(crate) entries: Vec<ScmEntry>,
    pub(crate) from: Option<String>,
}

fn read_listing(
    root: &Path,
    head: &[&str],
    tail: &[&str],
    timeout: Duration,
) -> Result<Vec<ScmEntry>, String> {
    let mut numstat: Vec<&str> = head.to_vec();
    numstat.extend(["--numstat", "-z"]);
    numstat.extend(tail);
    let mut names: Vec<&str> = head.to_vec();
    names.extend(["--name-status", "-z"]);
    names.extend(tail);
    let counts: HashMap<String, (u32, u32)> = git_text(root, &numstat, timeout)
        .map(|out| parse_numstat(&out))
        .unwrap_or_default();
    git_text(root, &names, timeout)
        .map(|out| parse_name_status(&out, &counts))
        .map_err(|err| err.to_string())
}

fn commit_files(root: &Path, id: &str, timeout: Duration) -> Result<Vec<ScmEntry>, String> {
    read_listing(
        root,
        &[
            "diff-tree",
            "--no-commit-id",
            "--root",
            "-r",
            "-M",
            "-m",
            "--first-parent",
            "--no-color",
        ],
        &[id],
        timeout,
    )
}

/// Read the files a commit scope lists.
pub(crate) fn read_scope(
    root: &Path,
    scope: &ChangeScope,
    timeout: Duration,
) -> Result<ScopeRead, String> {
    match scope {
        ChangeScope::All | ChangeScope::Uncommitted | ChangeScope::LastTurn => Ok(ScopeRead {
            entries: Vec::new(),
            from: None,
        }),
        ChangeScope::LastCommit => Ok(ScopeRead {
            entries: commit_files(root, "HEAD", timeout)?,
            from: None,
        }),
        ChangeScope::Commit(id) => Ok(ScopeRead {
            entries: commit_files(root, id, timeout)?,
            from: None,
        }),
        ChangeScope::Range { from, to } => {
            let parent = format!("{from}^");
            let start = match git_text(
                root,
                &["rev-parse", "--verify", "--quiet", &parent],
                timeout,
            ) {
                Ok(out) if !out.trim().is_empty() => out.trim().to_owned(),
                _ => EMPTY_TREE.to_owned(),
            };
            let entries = read_listing(
                root,
                &["diff", "-M", "--no-color"],
                &[&start, to.as_str()],
                timeout,
            )?;
            Ok(ScopeRead {
                entries,
                from: Some(start),
            })
        }
    }
}

impl State {
    /// The scope the Changes list shows.
    pub fn scm_scope(&self) -> &ChangeScope {
        &self.scm.scope
    }

    /// The files of the commit scope, once read.
    pub fn scm_scope_files(&self) -> Option<&ScopeFiles> {
        self.scm
            .scope_files
            .as_ref()
            .filter(|files| files.scope == self.scm.scope)
    }

    /// Show another scope. Commit scopes read their files; the list scrolls back to the top.
    pub fn scm_set_scope(&mut self, scope: ChangeScope) {
        self.scm.menu = None;
        self.scm.filter.set_text("");
        if self.scm.scope == scope {
            return;
        }
        self.scm.scroll = 0.0;
        self.scm.diff = None;
        self.scm.scope = scope.clone();
        self.scm.scope_files = None;
        if scope == ChangeScope::LastTurn {
            self.scm_reread_turn_scope();
        }
        if scope.is_commits() {
            self.scm.scope_files = Some(ScopeFiles {
                scope: scope.clone(),
                load: HistoryLoad::Loading,
                entries: Vec::new(),
                from: None,
            });
            self.depth_spawn(move |root, t| {
                let result = read_scope(root, &scope, t);
                DepthRead::Scope(scope, result)
            });
        }
    }

    /// Marks belong to a section of one scope, so a mark on a commit's file says nothing about
    /// the working tree's.
    fn viewed_key(&self, entry_area: ScmArea, path: &str) -> String {
        let scope = if entry_area == ScmArea::Branch {
            self.scm.scope.key()
        } else {
            String::new()
        };
        format!("{entry_area:?}\u{1f}{scope}\u{1f}{path}")
    }

    fn viewed_stamp(&self, path: &str) -> ViewedStamp {
        let meta = std::fs::metadata(self.scm_root().join(path)).ok()?;
        Some((meta.len(), meta.modified().ok()))
    }

    /// The user marked this row viewed and its file has not changed since.
    pub fn scm_is_viewed(&self, entry: &ScmEntry) -> bool {
        self.scm
            .viewed
            .contains_key(&self.viewed_key(entry.area, &entry.path))
    }

    pub fn scm_toggle_viewed(&mut self, area: ScmArea, path: &str) {
        let key = self.viewed_key(area, path);
        if self.scm.viewed.remove(&key).is_none() {
            let stamp = self.viewed_stamp(path);
            self.scm.viewed.insert(key, stamp);
        }
    }

    /// Drop the marks of files that changed since they were marked (run after each status read).
    pub(crate) fn scm_prune_viewed(&mut self) -> bool {
        let stale: Vec<String> = self
            .scm
            .viewed
            .iter()
            .filter(|(key, stamp)| {
                key.rsplit('\u{1f}')
                    .next()
                    .is_some_and(|path| self.viewed_stamp(path) != **stamp)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in &stale {
            self.scm.viewed.remove(key);
        }
        !stale.is_empty()
    }

    /// The latest checkpoint turn of the active session that changed files in this workspace.
    pub fn last_changed_turn(&self) -> Option<&crate::checkpoints::CheckpointTurn> {
        let workspace = self.ws.cwd.to_string_lossy();
        self.checkpoint_turns()
            .into_iter()
            .rev()
            .find(|turn| !turn.files.is_empty() && turn.workspace == workspace)
    }

    /// List the last turn's files again (a turn ended).
    pub(crate) fn scm_reread_turn_scope(&mut self) {
        if self.scm.scope != ChangeScope::LastTurn {
            return;
        }
        let entries = self.last_changed_turn().map_or_else(Vec::new, |turn| {
            turn.files
                .iter()
                .map(|file| ScmEntry {
                    path: file.path.clone(),
                    old_path: None,
                    area: ScmArea::Branch,
                    kind: turn_file_kind(&file.action),
                    counts: Some((file.added, file.removed)),
                    conflict: None,
                })
                .collect()
        });
        self.scm.scope_files = Some(ScopeFiles {
            scope: ChangeScope::LastTurn,
            load: HistoryLoad::Ready,
            entries,
            from: None,
        });
    }

    /// Read the scope's commits again (after a commit moved `HEAD`).
    pub(crate) fn scm_reread_scope(&mut self) {
        if !self.scm.scope.is_commits() {
            return;
        }
        let scope = self.scm.scope.clone();
        self.depth_spawn(move |root, t| {
            let result = read_scope(root, &scope, t);
            DepthRead::Scope(scope, result)
        });
    }

    pub(crate) fn apply_scope_read(
        &mut self,
        scope: ChangeScope,
        result: Result<ScopeRead, String>,
    ) {
        if scope != self.scm.scope {
            return;
        }
        self.scm.scope_files = Some(match result {
            Ok(read) => ScopeFiles {
                scope,
                load: HistoryLoad::Ready,
                entries: read.entries,
                from: read.from,
            },
            Err(said) => ScopeFiles {
                scope,
                load: HistoryLoad::Failed(said),
                entries: Vec::new(),
                from: None,
            },
        });
    }

    /// A press on a commit of the scope menu: Shift extends the commit scope to a range.
    pub fn scm_scope_press_commit(&mut self, id: &str) {
        let shift = self
            .scm
            .depth
            .press_mods
            .take()
            .filter(|(_, _, at)| at.elapsed() < Duration::from_secs(3))
            .is_some_and(|(shift, _, _)| shift);
        self.scm_scope_pick_commit(id, shift);
    }

    /// The menu entry of a commit: a plain pick shows that commit; with Shift held it extends the
    /// current commit scope to a range, oldest first.
    pub fn scm_scope_pick_commit(&mut self, id: &str, extend: bool) {
        let anchor = match &self.scm.scope {
            ChangeScope::Commit(anchor) if extend => Some(anchor.clone()),
            _ => None,
        };
        let Some(anchor) = anchor.filter(|anchor| anchor != id) else {
            self.scm_set_scope(ChangeScope::Commit(id.to_owned()));
            return;
        };
        // History lists newest first: the larger index is the older commit.
        let position = |wanted: &str| {
            self.scm
                .depth
                .commits
                .iter()
                .position(|commit| commit.id == wanted)
        };
        let (Some(a), Some(b)) = (position(&anchor), position(id)) else {
            self.scm_set_scope(ChangeScope::Commit(id.to_owned()));
            return;
        };
        let (from, to) = if a > b {
            (anchor, id.to_owned())
        } else {
            (id.to_owned(), anchor)
        };
        self.scm_set_scope(ChangeScope::Range { from, to });
    }

    /// Open or close the scope menu; the commits it lists come from the history read.
    pub fn scm_toggle_scope_menu(&mut self) {
        let opening = self.scm.menu != Some(ScmMenu::Scope);
        self.scm_toggle_menu(ScmMenu::Scope);
        if opening && self.scm.depth.commits.is_empty() {
            self.scm_history_refresh();
        }
    }

    /// The diff source of a file of the commit scope.
    pub(crate) fn scm_scope_diff_source(&self) -> Option<DiffSource> {
        match &self.scm.scope {
            ChangeScope::All | ChangeScope::Uncommitted | ChangeScope::LastTurn => None,
            ChangeScope::LastCommit => Some(DiffSource::Commit("HEAD".to_owned())),
            ChangeScope::Commit(id) => Some(DiffSource::Commit(id.clone())),
            ChangeScope::Range { to, .. } => {
                let from = self.scm_scope_files()?.from.clone()?;
                Some(DiffSource::Range {
                    from,
                    to: to.clone(),
                })
            }
        }
    }

    /// Distinct files of the everything and uncommitted scopes (0 when the repository is unread).
    pub fn scm_scope_summary_for(&self, scope: &ChangeScope) -> usize {
        let mut paths: Vec<&str> = Vec::new();
        if let Some(snapshot) = self.scm.snapshot.as_ref() {
            paths.extend(snapshot.entries.iter().map(|e| e.path.as_str()));
        }
        if *scope == ChangeScope::All
            && let Some(compare) = self.scm.compare.as_ref()
        {
            paths.extend(compare.entries.iter().map(|e| e.path.as_str()));
        }
        paths.sort_unstable();
        paths.dedup();
        paths.len()
    }

    /// Files listed under the scope, with added and removed lines.
    pub fn scm_scope_summary(&self) -> Option<(usize, Option<(u32, u32)>)> {
        let entries: Vec<&ScmEntry> = match &self.scm.scope {
            ChangeScope::All => {
                self.scm.snapshot.as_ref()?;
                return Some((self.scm_scope_summary_for(&ChangeScope::All), None));
            }
            ChangeScope::Uncommitted => self.scm.snapshot.as_ref()?.entries.iter().collect(),
            _ => self.scm_scope_files()?.entries.iter().collect(),
        };
        let mut paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        paths.sort_unstable();
        paths.dedup();
        let (mut added, mut removed, mut any) = (0u32, 0u32, false);
        for entry in &entries {
            if let Some((a, r)) = entry.counts {
                added = added.saturating_add(a);
                removed = removed.saturating_add(r);
                any = true;
            }
        }
        Some((paths.len(), any.then_some((added, removed))))
    }

    /// The section title of an area: the `Branch` section names the commits of a commit scope.
    pub fn scm_area_label(&self, area: ScmArea) -> String {
        match (&self.scm.scope, area) {
            (ChangeScope::Range { .. }, ScmArea::Branch) => {
                lumen_i18n::tr("scm.scope.section_range")
            }
            (ChangeScope::LastTurn, ScmArea::Branch) => lumen_i18n::tr("git.scope.section_turn"),
            (ChangeScope::LastCommit | ChangeScope::Commit(_), ScmArea::Branch) => {
                lumen_i18n::tr("scm.scope.section_commit")
            }
            _ => lumen_i18n::tr_source(area.label()),
        }
    }

    /// The entries the `Branch` section lists: the compare, or the commit scope's files.
    pub(crate) fn scm_branch_entries(&self) -> Vec<&ScmEntry> {
        if self.scm.scope.lists_own_files() {
            return self
                .scm_scope_files()
                .map(|files| files.entries.iter().collect())
                .unwrap_or_default();
        }
        self.scm
            .compare
            .as_ref()
            .map(|c| c.entries.iter().collect())
            .unwrap_or_default()
    }
}

fn turn_file_kind(action: &FileAction) -> ScmKind {
    match action {
        FileAction::Added => ScmKind::Added,
        FileAction::Modified => ScmKind::Modified,
        FileAction::Deleted => ScmKind::Deleted,
    }
}

/// Whether a scope's section is the only one listed.
pub(crate) fn scope_area_visible(scope: &ChangeScope, area: ScmArea) -> bool {
    match scope {
        ChangeScope::All => true,
        ChangeScope::Uncommitted => area != ScmArea::Branch,
        _ => area == ScmArea::Branch,
    }
}
