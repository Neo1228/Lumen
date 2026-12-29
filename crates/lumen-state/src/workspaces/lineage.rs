//! Parent and child worktrees, and removing a project from the sidebar.
//!
//! A child nests under its parent in the workspace list; the link is a path pair kept in the
//! list preferences. Removing a project hides its repository from the sidebar; nothing on disk
//! changes, and adding the folder again brings it back.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::list::WorkspaceRowView;
use crate::State;
use crate::status::StatusMessage;

/// Deepest nesting the list draws; deeper rows sit at this level.
pub(super) const MAX_DEPTH: usize = 4;

/// Reorder `rows` (already sorted) so each child follows its parent, and set every row's depth.
/// A child whose parent is not among `rows` stays a root row.
pub(super) fn nest_rows(rows: &mut [WorkspaceRowView]) {
    if rows.iter().all(|row| row.parent.is_empty()) {
        return;
    }
    let paths: HashSet<&str> = rows.iter().map(|row| row.path.as_str()).collect();
    let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut roots: Vec<usize> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if !row.parent.is_empty() && row.parent != row.path && paths.contains(row.parent.as_str()) {
            children.entry(row.parent.as_str()).or_default().push(index);
        } else {
            roots.push(index);
        }
    }
    let mut order: Vec<(usize, usize)> = Vec::with_capacity(rows.len());
    let mut seen: HashSet<usize> = HashSet::new();
    let mut stack: Vec<(usize, usize)> = roots.iter().rev().map(|&index| (index, 0)).collect();
    while let Some((index, depth)) = stack.pop() {
        if !seen.insert(index) {
            continue;
        }
        order.push((index, depth.min(MAX_DEPTH)));
        if let Some(kids) = children.get(rows[index].path.as_str()) {
            stack.extend(kids.iter().rev().map(|&kid| (kid, depth + 1)));
        }
    }
    // A cycle in stored links leaves rows unreached; keep them as roots.
    for index in 0..rows.len() {
        if seen.insert(index) {
            order.push((index, 0));
        }
    }
    let snapshot: Vec<WorkspaceRowView> = rows.to_vec();
    for (slot, (index, depth)) in rows.iter_mut().zip(order) {
        *slot = snapshot[index].clone();
        slot.depth = depth;
    }
}

/// Whether `path` can be a project of its own: neither a file-system root nor the home
/// directory, which hold everything else.
pub(crate) fn is_project_root(path: &Path) -> bool {
    let canonical = |path: &Path| {
        lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    };
    let path = canonical(path);
    path.parent().is_some()
        && lumen_common::host::home_dir().is_none_or(|home| canonical(&home) != path)
}

impl State {
    /// Worktrees of `path`'s repository that may become its parent: every other worktree that
    /// is not one of its descendants. Pairs of (path, display name).
    pub(crate) fn workspace_parent_candidates(&self, path: &str) -> Vec<(String, String)> {
        let prefs = &self.ws.nav.list.prefs;
        let Some(repo) = self.ws.nav.list.repos.iter().find(|repo| {
            repo.items
                .iter()
                .any(|item| item.entry.path.to_string_lossy() == path)
        }) else {
            return Vec::new();
        };
        repo.items
            .iter()
            .map(|item| item.entry.path.to_string_lossy().into_owned())
            .filter(|candidate| {
                candidate != path && !is_descendant(&prefs.parents, candidate, path)
            })
            .map(|candidate| {
                let name = prefs
                    .titles
                    .get(&candidate)
                    .filter(|title| !title.is_empty())
                    .cloned()
                    .unwrap_or_else(|| {
                        Path::new(&candidate).file_name().map_or_else(
                            || candidate.clone(),
                            |name| name.to_string_lossy().into_owned(),
                        )
                    });
                (candidate, name)
            })
            .collect()
    }

    /// Parent worktree of `path`, when one is set.
    pub(crate) fn workspace_parent(&self, path: &str) -> Option<String> {
        self.ws.nav.list.prefs.parents.get(path).cloned()
    }

    /// Nest `child` under `parent`; refused for itself and for cycles.
    pub(crate) fn nest_workspace(&mut self, child: &str, parent: &str) {
        if child == parent || is_descendant(&self.ws.nav.list.prefs.parents, parent, child) {
            return;
        }
        self.ws
            .nav
            .list
            .prefs
            .parents
            .insert(child.to_owned(), parent.to_owned());
        self.save_nav_prefs();
    }

    /// Menu row: set (or, with `None`, clear) the parent of the worktree at `child`.
    pub(crate) fn set_workspace_parent(&mut self, child: &str, parent: Option<&str>) {
        match parent {
            Some(parent) => {
                if child == parent || is_descendant(&self.ws.nav.list.prefs.parents, parent, child)
                {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("sidebar_home.msg.parent_cycle"));
                    return;
                }
                self.nest_workspace(child, parent);
            }
            None => {
                if self.ws.nav.list.prefs.parents.remove(child).is_some() {
                    self.save_nav_prefs();
                }
            }
        }
    }

    /// Fold the child worktrees away from the list, or show them again.
    pub fn toggle_child_workspaces(&mut self) {
        let hide = !self.ws.nav.list.prefs.hide_children;
        self.ws.nav.list.prefs.hide_children = hide;
        self.save_nav_prefs();
        self.status = StatusMessage::info(lumen_i18n::tr(if hide {
            "sidebar_home.msg.children_hidden"
        } else {
            "sidebar_home.msg.children_shown"
        }));
    }

    /// Whether the list folds child worktrees away.
    pub fn child_workspaces_hidden(&self) -> bool {
        self.ws.nav.list.prefs.hide_children
    }

    /// Menu row: open the parent worktree of `child`.
    pub(crate) fn open_parent_workspace(&mut self, child: &str) {
        if let Some(parent) = self.workspace_parent(child) {
            self.open_workspace_row(&parent);
        }
    }

    /// Menu row: open the new-workspace dialog on `parent`'s project; the worktree it creates
    /// nests under `parent`.
    pub(crate) fn new_child_workspace(&mut self, parent: &str) {
        let root = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .find(|repo| {
                repo.items
                    .iter()
                    .any(|item| item.entry.path.to_string_lossy() == parent)
            })
            .map(|repo| repo.root.clone());
        self.open_new_workspace_in(root.as_deref(), Some(parent.to_owned()));
    }

    /// Every worktree nested below `path` in the parent links, deepest first (children before
    /// their parents, the order to remove them in). Empty for a worktree with no children.
    pub(crate) fn workspace_descendants(&self, path: &str) -> Vec<String> {
        let parents = &self.ws.nav.list.prefs.parents;
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for (child, parent) in parents {
            children
                .entry(parent.as_str())
                .or_default()
                .push(child.as_str());
        }
        for list in children.values_mut() {
            list.sort_unstable();
        }
        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        seen.insert(path);
        // Post-order walk with an explicit stack: (node, its children already pushed).
        let mut stack: Vec<(&str, bool)> = vec![(path, false)];
        while let Some((node, expanded)) = stack.pop() {
            if expanded {
                if node != path {
                    out.push(node.to_owned());
                }
                continue;
            }
            stack.push((node, true));
            if let Some(kids) = children.get(node) {
                for &kid in kids.iter().rev() {
                    if seen.insert(kid) {
                        stack.push((kid, false));
                    }
                }
            }
        }
        out
    }

    /// A worktree went away: its children become top-level rows.
    pub(crate) fn forget_workspace_lineage(&mut self, path: &str) {
        let parents = &mut self.ws.nav.list.prefs.parents;
        let before = parents.len();
        parents.remove(path);
        parents.retain(|_, parent| parent != path);
        if parents.len() != before {
            self.save_nav_prefs();
        }
    }

    /// Project header menu: open the New workspace dialog on this project.
    pub fn new_workspace_in_project(&mut self, root: &str) {
        self.open_new_workspace_in(Some(Path::new(root)), None);
    }

    /// Name of the launch folder the fresh home offers to open as a project: not the home
    /// directory or a file-system root, which are no project.
    #[must_use]
    pub fn launch_folder_name(&self) -> Option<String> {
        if !self.ws.cwd.is_dir() || !is_project_root(&self.ws.cwd) {
            return None;
        }
        Some(self.ws.cwd.file_name()?.to_string_lossy().into_owned())
    }

    /// Whether the project at `root` is a plain folder without git.
    pub(crate) fn is_folder_project(&self, root: &Path) -> bool {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .any(|repo| !repo.git && repo.root == root)
    }

    /// The folder the app was started in is listed as a project, so the home never asks to add
    /// what the file tree already shows. A project removed before stays removed, and a folder
    /// inside a repository is left to the repository's own entry.
    pub(crate) fn adopt_launch_folder(&mut self) {
        if self.launch_folder_name().is_none() {
            return;
        }
        let folder =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        // A repository of its own (even nested in another one) is a project.
        let inside_repo = !folder.join(".git").exists()
            && folder
                .ancestors()
                .skip(1)
                .any(|above| above.join(".git").exists());
        let root = folder.to_string_lossy().into_owned();
        if !inside_repo && !self.ws.nav.list.prefs.removed_projects.contains(&root) {
            self.remember_folder_project(&folder);
        }
    }

    /// The home button: the launch folder becomes a project.
    pub fn open_launch_folder(&mut self) {
        let folder = self.ws.cwd.clone();
        self.set_workspace(&folder);
        self.remember_folder_project(&folder);
    }

    /// The person opened `path` as a project: list it even without git, and list it again if
    /// it was removed.
    pub(crate) fn remember_folder_project(&mut self, path: &Path) {
        let canonical =
            lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let root = canonical.to_string_lossy().into_owned();
        let prefs = &mut self.ws.nav.list.prefs;
        prefs.removed_projects.remove(&root);
        // The home directory and a file-system root hold everything else: never a plain-folder
        // project (a git repository there is still listed by the scan).
        if is_project_root(&canonical) {
            prefs.folders.insert(root);
        }
        self.save_nav_prefs();
        self.request_workspace_scan();
        self.setup_note_repo_added();
    }

    /// Project header menu: remove the project from the sidebar. The folder and its worktrees
    /// stay on disk; the project holding the open workspace cannot be removed.
    pub(crate) fn remove_project(&mut self, root: &str) {
        let canonical =
            lumen_common::paths::canonicalize(root).unwrap_or_else(|_| PathBuf::from(root));
        // The open workspace belongs to the deepest worktree that contains it: a folder project
        // above that one does not hold it.
        let owner = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .flat_map(|repo| repo.items.iter().map(move |item| (repo, &item.entry.path)))
            .filter(|(_, path)| self.ws.cwd.starts_with(path))
            .max_by_key(|(_, path)| path.components().count())
            .map(|(repo, _)| repo);
        let holds_cwd = owner.map_or_else(
            || self.ws.cwd.starts_with(&canonical),
            |repo| repo.root.to_string_lossy() == root,
        );
        // A home or root folder saved by an earlier build can always be removed.
        let removable = !is_project_root(&canonical) && self.is_folder_project(Path::new(root));
        if holds_cwd && !removable {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.switch_to_another_workspace_first",
            ));
            return;
        }
        let name = Path::new(root).file_name().map_or_else(
            || root.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        self.ws
            .nav
            .list
            .prefs
            .removed_projects
            .insert(root.to_owned());
        self.ws
            .nav
            .list
            .repos
            .retain(|repo| repo.root.to_string_lossy() != root);
        self.save_nav_prefs();
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "sidebar_home.msg.project_removed",
            &[(
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
            )],
        ));
    }

    /// Header drag: put the project at `root` in front of (or, with `after`, behind) the project
    /// at `target` and keep the arrangement.
    pub(crate) fn move_project_to(&mut self, root: &str, target: &str, after: bool) {
        if root == target {
            return;
        }
        let mut order: Vec<String> = self
            .workspace_list_view()
            .groups
            .into_iter()
            .map(|group| group.root)
            .filter(|group_root| !group_root.is_empty())
            .collect();
        let Some(at) = order.iter().position(|item| item == root) else {
            return;
        };
        let item = order.remove(at);
        let Some(to) = order.iter().position(|other| other == target) else {
            return;
        };
        order.insert(if after { to + 1 } else { to }, item);
        self.ws.nav.list.prefs.project_order = order;
        self.save_nav_prefs();
    }

    /// The project header being dragged and where a drop would land: the dragged project's root
    /// and, once over another header, that header's root and whether the drop is behind it.
    pub fn project_drag(&self) -> Option<(&str, Option<(&str, bool)>)> {
        match self.layout.drag.workspace()? {
            crate::drag::WorkspaceDrag::ProjectMoving { root, over } => Some((
                root.as_str(),
                over.as_ref()
                    .map(|(target, after)| (target.as_str(), *after)),
            )),
            _ => None,
        }
    }

    /// Project header menu: move the project one place up (`delta` -1) or down (+1) and keep the
    /// arrangement.
    pub fn move_project(&mut self, root: &str, delta: i32) {
        let mut order: Vec<String> = self
            .workspace_list_view()
            .groups
            .into_iter()
            .map(|group| group.root)
            .filter(|group_root| !group_root.is_empty())
            .collect();
        let Some(at) = order.iter().position(|item| item == root) else {
            return;
        };
        let to = if delta < 0 {
            at.saturating_sub(1)
        } else {
            (at + 1).min(order.len() - 1)
        };
        if to == at {
            return;
        }
        let item = order.remove(at);
        order.insert(to, item);
        self.ws.nav.list.prefs.project_order = order;
        self.save_nav_prefs();
    }

    /// Removed projects as (root, name), for the restore rows.
    pub(crate) fn removed_projects(&self) -> Vec<(String, String)> {
        self.ws
            .nav
            .list
            .prefs
            .removed_projects
            .iter()
            .map(|root| {
                let name = Path::new(root)
                    .file_name()
                    .map_or_else(|| root.clone(), |name| name.to_string_lossy().into_owned());
                (root.clone(), name)
            })
            .collect()
    }

    /// Bring a removed project back into the sidebar.
    pub(crate) fn restore_project(&mut self, root: &str) {
        if self.ws.nav.list.prefs.removed_projects.remove(root) {
            self.save_nav_prefs();
            self.request_workspace_scan();
        }
    }

    /// Drop removed projects from a fresh scan. A project holding the open workspace is shown
    /// again (opening a folder or cloning brings its project back); true when that cleared one.
    pub(super) fn drop_removed_projects(&mut self, repos: &mut Vec<super::list::ScanRepo>) -> bool {
        let cwd = self.ws.cwd.clone();
        let removed = &mut self.ws.nav.list.prefs.removed_projects;
        if removed.is_empty() {
            return false;
        }
        let before = removed.len();
        repos.retain(|repo| {
            let key = repo.root.to_string_lossy();
            if !removed.contains(key.as_ref()) {
                return true;
            }
            if repo
                .items
                .iter()
                .any(|item| cwd.starts_with(&item.entry.path))
            {
                removed.remove(key.as_ref());
                return true;
            }
            false
        });
        removed.len() != before
    }
}

/// Whether `node` sits below `ancestor` in the parent links.
fn is_descendant(
    parents: &std::collections::BTreeMap<String, String>,
    node: &str,
    ancestor: &str,
) -> bool {
    let mut current = node;
    for _ in 0..64 {
        match parents.get(current) {
            Some(parent) if parent == ancestor => return true,
            Some(parent) => current = parent,
            None => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(path: &str, parent: &str) -> WorkspaceRowView {
        WorkspaceRowView {
            path: path.to_owned(),
            parent: parent.to_owned(),
            ..WorkspaceRowView::default()
        }
    }

    #[test]
    fn starting_in_a_folder_lists_it_once_and_respects_a_removal() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-lineage", "adopt");
        let folder = dir.join("notes");
        std::fs::create_dir_all(&folder).expect("folder");
        // A broken gitfile keeps git from answering for a checkout above the temp directory.
        std::fs::write(folder.join(".git"), "not a gitfile").expect("gitfile");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&folder);
        state.adopt_launch_folder();
        let root = state
            .ws
            .nav
            .list
            .prefs
            .folders
            .iter()
            .find(|root| root.ends_with("notes"))
            .cloned()
            .expect("adopted");
        state.ws.nav.list.prefs.folders.clear();
        state.ws.nav.list.prefs.removed_projects.insert(root);
        state.adopt_launch_folder();
        assert!(
            state.ws.nav.list.prefs.folders.is_empty(),
            "a removed project stays removed"
        );
    }

    #[test]
    fn children_follow_their_parent_and_cycles_stay_roots() {
        let mut rows = vec![
            row("/a", ""),
            row("/b", "/a"),
            row("/c", ""),
            row("/d", "/b"),
            row("/x", "/y"),
            row("/y", "/x"),
        ];
        nest_rows(&mut rows);
        let order: Vec<(&str, usize)> = rows.iter().map(|r| (r.path.as_str(), r.depth)).collect();
        assert_eq!(
            order,
            vec![
                ("/a", 0),
                ("/b", 1),
                ("/d", 2),
                ("/c", 0),
                ("/x", 0),
                ("/y", 0)
            ]
        );
    }

    #[test]
    fn descendants_are_found_through_the_links() {
        let parents: std::collections::BTreeMap<String, String> = [("/b", "/a"), ("/c", "/b")]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        assert!(is_descendant(&parents, "/c", "/a"));
        assert!(!is_descendant(&parents, "/a", "/c"));
    }
}
