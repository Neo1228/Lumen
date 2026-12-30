//! What the list rows can do.

use super::*;

impl State {
    /// Switch to the worktree at `path` and put it back among the awake ones.
    pub fn open_workspace_row(&mut self, path: &str) {
        let target = PathBuf::from(path);
        self.ws.nav.list.prefs.sleeping.remove(path);
        self.clear_workspace_unread(path);
        self.set_workspace(&target);
        self.request_workspace_scan();
        self.save_nav_prefs();
    }

    pub fn toggle_workspace_group(&mut self, root: &str) {
        let collapsed = &mut self.ws.nav.list.prefs.collapsed;
        if !collapsed.remove(root) {
            collapsed.insert(root.to_owned());
        }
        self.save_nav_prefs();
    }

    /// Fold every repository group, or unfold them all when they all are folded.
    pub fn toggle_all_workspace_groups(&mut self) {
        let roots: Vec<String> = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .map(|repo| repo.root.to_string_lossy().into_owned())
            .collect();
        let all_folded = roots
            .iter()
            .all(|root| self.ws.nav.list.prefs.collapsed.contains(root));
        if all_folded {
            self.ws.nav.list.prefs.collapsed.clear();
        } else {
            self.ws.nav.list.prefs.collapsed.extend(roots);
        }
        self.save_nav_prefs();
    }

    /// Items (group headers and rows) of the Projects list, the unit its scroll counts in.
    pub(crate) fn workspace_scroll_items(&self) -> usize {
        let view = self.workspace_list_view();
        let header_items = usize::from(view.group_by != GroupBy::None);
        view.groups
            .iter()
            .map(|group| header_items + group.rows.len())
            .sum()
    }

    /// The list's "N more" note: page down, or back to the top once the end is in view.
    pub fn page_workspaces(&mut self) {
        let list = &self.ws.nav.list;
        let next = if list.last_hidden.get() == 0 {
            0
        } else {
            list.scroll.saturating_add(WORKSPACE_PAGE)
        };
        let last = self.workspace_scroll_items().saturating_sub(1);
        self.ws.nav.list.scroll = next.min(last);
    }

    /// Wheel over the Projects list: `delta` pixels, positive scrolls up. Scrolling down stops
    /// once the last row is in view.
    pub(crate) fn scroll_workspaces(&mut self, delta: f32) {
        if !delta.is_finite() || (delta < 0.0 && self.ws.nav.list.last_hidden.get() == 0) {
            return;
        }
        let last = self.workspace_scroll_items().saturating_sub(1);
        self.ws.nav.list.scroll = Self::step_offset(self.ws.nav.list.scroll, delta, 34.0, last);
    }

    pub fn toggle_workspace_group_by(&mut self) {
        let prefs = &mut self.ws.nav.list.prefs;
        prefs.group_by = prefs.group_by.next();
        self.save_nav_prefs();
    }

    /// The workspace card being dragged and the card it is over, for the drop indicator.
    pub fn workspace_drag_paths(&self) -> (Option<&str>, Option<&str>) {
        match self.layout.drag.workspace() {
            Some(drag) => (Some(drag.path()), drag.over()),
            None => (None, None),
        }
    }

    /// The part of the target card the carried workspace card is over.
    pub fn workspace_drag_zone(&self) -> crate::drag::WorkspaceDropZone {
        self.layout
            .drag
            .workspace()
            .map_or(crate::drag::WorkspaceDropZone::Before, |drag| drag.zone())
    }

    /// Drop `dragged` on `target`: in front of it, behind it, or nested under it, by `zone`.
    /// A reorder also puts the card at the target's level (under the target's parent); a card
    /// never lands inside its own subtree.
    pub(crate) fn drop_workspace_row(
        &mut self,
        dragged: &str,
        target: &str,
        zone: crate::drag::WorkspaceDropZone,
    ) {
        use crate::drag::WorkspaceDropZone;
        if dragged == target {
            return;
        }
        if self
            .workspace_descendants(dragged)
            .iter()
            .any(|path| path == target)
        {
            self.status = StatusMessage::info(lumen_i18n::tr("sidebar_home.msg.parent_cycle"));
            return;
        }
        match zone {
            WorkspaceDropZone::Nest => {
                let candidate = self
                    .workspace_parent_candidates(dragged)
                    .iter()
                    .any(|(path, _)| path == target);
                if !candidate {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("sidebar_home.msg.nest_other_project"));
                    return;
                }
                self.nest_workspace(dragged, target);
            }
            WorkspaceDropZone::Before | WorkspaceDropZone::After => {
                let level = self.ws.nav.list.prefs.parents.get(target).cloned();
                // Only a card of the target's own project can join its level.
                let same_project = self
                    .workspace_parent_candidates(dragged)
                    .iter()
                    .any(|(path, _)| path == target);
                if !self.move_workspace_row_at(dragged, target, zone == WorkspaceDropZone::After) {
                    return;
                }
                if same_project {
                    let parents = &mut self.ws.nav.list.prefs.parents;
                    match level {
                        Some(parent) => {
                            parents.insert(dragged.to_owned(), parent);
                        }
                        None => {
                            parents.remove(dragged);
                        }
                    }
                    self.save_nav_prefs();
                }
            }
        }
    }

    /// Preview facts of the workspace card currently being dragged: (name, branch, pointer, count).
    pub fn workspace_drag_preview(&self) -> Option<(String, String, (f32, f32), usize)> {
        let crate::drag::Drag::Workspace(crate::drag::WorkspaceDrag::Moving { path, .. }) =
            &self.layout.drag
        else {
            return None;
        };
        let facts = self.jump_workspace_facts(path);
        let name = Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(path.as_str())
            .to_owned();
        let branch = if facts.branch.is_empty() {
            facts.repo
        } else {
            facts.branch
        };
        Some((name, branch, self.frame.pointer, 1))
    }

    /// Put `dragged` in front of (or, with `after`, behind) `target` in the manual order.
    pub(crate) fn move_workspace_row_at(
        &mut self,
        dragged: &str,
        target: &str,
        after: bool,
    ) -> bool {
        if dragged == target {
            return false;
        }
        let visible = self.workspace_list_view();
        let mut order: Vec<String> = visible
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| row.path)
            .collect();
        let Some(from) = order.iter().position(|path| path == dragged) else {
            return false;
        };
        order.remove(from);
        let Some(to) = order.iter().position(|path| path == target) else {
            return false;
        };
        order.insert(if after { to + 1 } else { to }, dragged.to_owned());
        let prefs = &mut self.ws.nav.list.prefs;
        prefs.order = order;
        prefs.sort = SortBy::Manual;
        self.save_nav_prefs();
        true
    }

    pub fn cycle_workspace_sort(&mut self) {
        let prefs = &mut self.ws.nav.list.prefs;
        prefs.sort = prefs.sort.next();
        self.save_nav_prefs();
    }

    /// Show the Active, Sleeping or Archived worktrees.
    pub fn set_workspace_view(&mut self, view: ViewFilter) {
        self.ws.nav.list.prefs.view = view;
        self.save_nav_prefs();
    }

    /// What the Jump palette shows for the workspace at `path`, from the last worktree scan:
    /// branch, repository folder name, newest commit time, sleeping and unread marks.
    pub(crate) fn jump_workspace_facts(&self, path: &str) -> JumpWorkspaceFacts {
        let mut facts = JumpWorkspaceFacts {
            sleeping: self.ws.nav.list.prefs.sleeping.contains(path),
            unread: self.ws.nav.list.unread.contains_key(path),
            ..JumpWorkspaceFacts::default()
        };
        for repo in &self.ws.nav.list.repos {
            if let Some(item) = repo
                .items
                .iter()
                .find(|item| item.entry.path.to_string_lossy() == path)
            {
                facts.known = true;
                facts.branch = item.entry.branch.clone().unwrap_or_default();
                facts.repo = repo
                    .root
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                facts.last_commit = item.evidence.last_commit;
                break;
            }
        }
        facts
    }

    /// Progress of the Onboarding checklist: how many of the eight "Getting started" milestones
    /// are done.
    pub fn checklist_progress(&self) -> (usize, usize) {
        self.setup_guide_progress()
    }

    /// Whether the Onboarding checklist row was hidden from the sidebar.
    pub fn checklist_hidden(&self) -> bool {
        self.ws.nav.list.prefs.checklist_hidden
    }

    /// Hide the Onboarding checklist row and remember the choice.
    pub fn hide_checklist(&mut self) {
        self.ws.nav.list.prefs.checklist_hidden = true;
        self.save_nav_prefs();
    }

    /// Open the Onboarding checklist: the "Getting started" dialog.
    pub fn open_checklist(&mut self) {
        self.open_setup_guide();
    }

    /// Whether a top-level sidebar section (Agents, Activity, Sessions) is folded.
    pub fn sidebar_section_collapsed(&self, section: SidebarSection) -> bool {
        self.ws
            .nav
            .list
            .prefs
            .collapsed_sections
            .contains(section.key())
    }

    /// Bring the workspace the app is in into view: show the Active list without a search
    /// filter, unfold its repository group and the Projects section, and open the sidebar.
    pub fn reveal_active_workspace(&mut self) {
        // The workspace list belongs to the chat route.
        self.close_page();
        self.chats.search.clear();
        self.chats.searching = false;
        self.chats.search_cache.borrow_mut().take();
        let reveal_path = self
            .active_worktree()
            .map(|path| path.to_string_lossy().into_owned());
        if let Some(path) = reveal_path {
            self.frame.workspace_reveal_serial = self.frame.workspace_reveal_serial.wrapping_add(1);
            self.frame.workspace_reveal = Some((
                path,
                self.store.clock.now(),
                self.frame.workspace_reveal_serial,
            ));
        }
        let root = self.active_worktree().and_then(|path| {
            self.ws
                .nav
                .list
                .repos
                .iter()
                .find(|repo| path.starts_with(&repo.root))
                .map(|repo| repo.root.to_string_lossy().into_owned())
        });
        let prefs = &mut self.ws.nav.list.prefs;
        prefs.view = ViewFilter::Active;
        prefs
            .collapsed_sections
            .remove(SidebarSection::Projects.key());
        if let Some(root) = root {
            prefs.collapsed.remove(&root);
        }
        self.save_nav_prefs();
        if !self.panels().sidebar_open {
            self.toggle_sidebar();
        }
    }

    /// Fold or unfold a top-level sidebar section and remember the choice.
    pub fn toggle_sidebar_section(&mut self, section: SidebarSection) {
        let folded = &mut self.ws.nav.list.prefs.collapsed_sections;
        if !folded.remove(section.key()) {
            folded.insert(section.key().to_owned());
        }
        self.save_nav_prefs();
    }

    /// Why the worktree at `path` may not sleep or be archived, if it may not.
    pub(crate) fn refuse_hiding(&self, path: &str) -> Option<&'static str> {
        let target = Path::new(path);
        let is_main = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .any(|repo| repo.root == target);
        if self.active_worktree() == Some(target) {
            Some("state.msg.switch_to_another_workspace_first")
        } else if is_main {
            Some("state.msg.the_main_checkout_stays_in_the_list")
        } else {
            None
        }
    }

    /// Put the worktree to sleep (dimmed, out of the default list), or wake it.
    pub fn toggle_workspace_sleep(&mut self, path: &str) {
        if self.ws.nav.list.prefs.sleeping.remove(path) {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.workspace_awake"));
        } else if let Some(reason) = self.refuse_hiding(path) {
            self.status = StatusMessage::info(lumen_i18n::tr(reason));
            return;
        } else {
            self.ws.nav.list.prefs.archived.remove(path);
            self.ws.nav.list.prefs.sleeping.insert(path.to_owned());
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.workspace_sleeping"));
        }
        self.save_nav_prefs();
    }

    /// Whether any of `paths` may go to sleep (none is the open workspace or a main checkout).
    pub(crate) fn can_sleep_any_of<'a>(&self, mut paths: impl Iterator<Item = &'a str>) -> bool {
        paths.any(|path| self.refuse_hiding(path).is_none())
    }

    /// Put the worktree and every worktree nested below it to sleep. The open workspace and
    /// main checkouts stay awake; the rest of the family sleeps.
    pub fn sleep_workspace_with_nested(&mut self, path: &str) {
        let mut family = self.workspace_descendants(path);
        family.push(path.to_owned());
        let mut slept = 0usize;
        for member in &family {
            if self.refuse_hiding(member).is_some()
                || self.ws.nav.list.prefs.sleeping.contains(member)
            {
                continue;
            }
            self.ws.nav.list.prefs.archived.remove(member);
            self.ws.nav.list.prefs.sleeping.insert(member.clone());
            slept += 1;
        }
        if slept == 0 {
            let reason = self
                .refuse_hiding(path)
                .unwrap_or("state.msg.workspace_sleeping");
            self.status = StatusMessage::info(lumen_i18n::tr(reason));
            return;
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "sidebar_home.workspaces.slept_nested",
            &[("n", lumen_i18n::Arg::Usize(slept))],
        ));
        self.save_nav_prefs();
    }

    /// Archive the worktree (only the Archived view lists it), or restore it.
    pub fn toggle_workspace_archive(&mut self, path: &str) {
        if self.ws.nav.list.prefs.archived.remove(path) {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.workspace_restored"));
        } else if let Some(reason) = self.refuse_hiding(path) {
            self.status = StatusMessage::info(lumen_i18n::tr(reason));
            return;
        } else {
            self.ws.nav.list.prefs.sleeping.remove(path);
            self.ws.nav.list.prefs.archived.insert(path.to_owned());
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.workspace_archived"));
        }
        self.save_nav_prefs();
    }

    /// Forget sleep and archive marks of worktrees that no longer exist.
    pub(crate) fn prune_nav_marks(&mut self) {
        let known: std::collections::HashSet<String> = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .flat_map(|repo| repo.items.iter())
            .map(|item| item.entry.path.to_string_lossy().into_owned())
            .collect();
        if known.is_empty() {
            return;
        }
        let prefs = &mut self.ws.nav.list.prefs;
        let before = prefs.sleeping.len() + prefs.archived.len() + prefs.titles.len();
        prefs.sleeping.retain(|path| known.contains(path));
        prefs.archived.retain(|path| known.contains(path));
        prefs.titles.retain(|path, _| known.contains(path));
        if prefs.sleeping.len() + prefs.archived.len() + prefs.titles.len() != before {
            self.save_nav_prefs();
        }
    }
}
