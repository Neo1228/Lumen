//! Building the workspace rows.

use std::collections::HashSet;
use std::sync::Arc;

use lumen_companion::window_registry::workspace_key;

use super::*;

/// What every row of one list asks about, worked out once: asking per row locked and copied
/// the approvals and walked all rows again for each.
pub(crate) struct RowContext {
    approvals: Vec<Arc<PendingApproval>>,
    /// Folders of the running chat turns that a row lists.
    turn_folders: Vec<PathBuf>,
    /// The folder each waiting chat-turn call asks from; `None` when no row lists it.
    asking: Vec<Option<PathBuf>>,
    /// Workspaces other windows hold.
    claimed: HashSet<String>,
}

impl RowContext {
    /// Whether the chat turn's status belongs to the card at `path`: its own folder, or the
    /// open card when no listed worktree matches (a seeded scene).
    fn turn_shown_on(&self, path: &Path, active: bool) -> bool {
        if self.turn_folders.is_empty() {
            active
        } else {
            self.turn_folders.iter().any(|at| at == path)
        }
    }

    /// Only the row of an asking turn's folder waits, not every row with a turn. A turn in a
    /// folder no row lists shows on the active row.
    fn asks_on(&self, path: &Path, active: bool) -> bool {
        self.asking
            .iter()
            .any(|at| at.as_deref().map_or(active, |at| at == path))
    }
}

impl State {
    pub(crate) fn row_context(&self) -> RowContext {
        let approvals = self.chat.approval.gate.pending();
        let turn_folders = self
            .chat
            .turn
            .running()
            .map(|(_, run)| run.cwd.clone())
            .filter(|at| self.lists_worktree(at))
            .collect();
        let asking = approvals
            .iter()
            .filter(|item| matches!(item.owner, crate::approvals::Owner::Turn(_)))
            .map(|item| Some(self.approval_cwd(item)).filter(|cwd| self.lists_worktree(cwd)))
            .collect();
        RowContext {
            turn_folders,
            asking,
            claimed: self.ws.windows.claimed_keys(),
            approvals,
        }
    }

    pub(crate) fn workspace_list_pending(&self) -> bool {
        self.ws.nav.list.scanning()
    }

    pub(crate) fn save_nav_prefs(&mut self) {
        if let Err(err) = prefs::save(&self.ws.nav.dir, &mut self.ws.nav.list.prefs) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_save_workspace_list_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
        }
    }

    /// The path `row` is in this list's sense of "the workspace the app is in".
    pub(crate) fn active_worktree(&self) -> Option<&Path> {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .flat_map(|repo| repo.items.iter())
            .map(|item| item.entry.path.as_path())
            .filter(|path| self.ws.cwd.starts_with(path))
            .max_by_key(|path| path.as_os_str().len())
    }

    /// Whether the sidebar has a row for `path`.
    pub(crate) fn lists_worktree(&self, path: &Path) -> bool {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .any(|repo| repo.items.iter().any(|item| item.entry.path == path))
    }

    pub(crate) fn running_agents_in(&self, path: &Path) -> usize {
        self.fleet
            .agents
            .iter()
            .filter(|run| run.status == RunState::Running)
            .filter(|run| self.fleet.folder_of(run.id).is_some_and(|ws| ws == path))
            .count()
    }

    /// Whether the card at `path` has its run script running.
    pub(crate) fn row_running(&self, repo: &ScanRepo, path: &Path) -> bool {
        repo.extras.runnable && self.worktree_running(&path.to_string_lossy())
    }

    /// The warning of the card at `path` when other worktrees change its files.
    pub(crate) fn row_overlap(&self, repo: &ScanRepo, path: &Path) -> Option<RowOverlap> {
        let found = repo.extras.overlaps.get(path)?;
        let mut files: Vec<String> = found.iter().flat_map(|o| o.files.clone()).collect();
        files.sort();
        files.dedup();
        Some(RowOverlap {
            with: found
                .iter()
                .map(|o| {
                    self.ws
                        .nav
                        .list
                        .prefs
                        .titles
                        .get(o.with.to_string_lossy().as_ref())
                        .cloned()
                        .unwrap_or_else(|| dir_name(&o.with))
                })
                .collect(),
            files,
            conflicts: found.iter().any(|o| o.conflicts),
        })
    }

    pub(crate) fn row_view(
        &self,
        repo: &ScanRepo,
        item: &ScanItem,
        active: Option<&Path>,
        context: &RowContext,
    ) -> WorkspaceRowView {
        let path = item.entry.path.as_path();
        let key = path.to_string_lossy().into_owned();
        let main = path == repo.root;
        let prefs = &self.ws.nav.list.prefs;
        let is_active = active == Some(path);
        let name = prefs
            .titles
            .get(&key)
            .filter(|title| !title.is_empty())
            .cloned()
            .unwrap_or_else(|| dir_name(path));
        let meta = self
            .ws
            .workspace_meta
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let approvals = context.approvals.as_slice();
        let turn_here = context.turn_shown_on(path, is_active);
        let main_waiting = context.asks_on(path, is_active);
        let external_needs_you =
            self.agent_status_workspace_dot(&key) == Some(crate::DotState::NeedsYou);
        let needs_you = main_waiting
            || external_needs_you
            || self.orchestration_waits_in(path)
            || approvals.iter().any(|a| {
                matches!(a.owner, crate::approvals::Owner::Agent(id) if self.fleet.folder_of(id) == Some(&item.entry.path))
            })
            || self.fleet.agents.iter().any(|run| {
                run.status == RunState::Running
                    && self.fleet.folder_of(run.id) == Some(&item.entry.path)
                    && self.run_waits_on(approvals, run.id)
            });
        let busy = turn_here && self.busy();
        let unread_mark = self.ws.nav.list.unread.get(&key).filter(|_| !is_active);
        let mut marks = self.workspace_marks(path, is_active, main_waiting, unread_mark, approvals);
        if let Some(seeded) = self.ws.nav.list.scene_marks.get(&key) {
            marks.extend(seeded.iter().cloned());
            marks.sort_by_key(|mark| mark_rank(mark.state));
        }
        let overlap = self.row_overlap(repo, &item.entry.path);
        let session_activity = if is_active {
            self.active_session()
                .map(|session| session.updated)
                .filter(|at| *at > 0)
        } else {
            None
        };
        let activity = [
            self.agent_activity(&key, &item.entry.path),
            item.evidence.last_commit,
            session_activity,
            unread_mark.map(|mark| mark.at),
        ]
        .into_iter()
        .flatten()
        .max();
        WorkspaceRowView {
            runnable: repo.extras.runnable,
            running: self.row_running(repo, path),
            overlap,
            main,
            active: is_active,
            sleeping: prefs.sleeping.contains(&key),
            archived: prefs.archived.contains(&key),
            locked: item.entry.locked
                || !context.claimed.is_empty() && context.claimed.contains(&workspace_key(path)),
            missing: item.entry.prunable,
            dirty: item.evidence.dirty,
            ahead: item.evidence.ahead.unwrap_or(0),
            behind: item.evidence.behind.unwrap_or(0),
            status: meta.status,
            comment: meta.comment,
            agents: self.running_agents_in(path),
            busy,
            last_commit: item.evidence.last_commit,
            pr: self
                .ws
                .nav
                .pr
                .badge_for(&repo.root, item.entry.branch.as_deref().unwrap_or("")),
            branch: if repo.git {
                item.entry.branch.clone().unwrap_or_default()
            } else {
                // Shown where the branch goes; it is a note, not a branch name.
                lumen_i18n::tr("sidebar_home.workspace.no_git")
            },
            name,
            needs_you,
            marks,
            unread: unread_mark.is_some(),
            activity,
            pinned: prefs.pinned.contains(&key),
            muted: self.is_workspace_muted(path),
            color: prefs.colors.get(&key).cloned().unwrap_or_default(),
            notes: prefs.notes.get(&key).cloned().unwrap_or_default(),
            parent: prefs.parents.get(&key).cloned().unwrap_or_default(),
            depth: 0,
            path: key,
        }
    }

    /// When an agent last did something in a workspace that need not be the open one.
    pub(crate) fn agent_activity(&self, key: &str, path: &Path) -> Option<u64> {
        // Scenes seed their ages; "now" would reorder rows across a second boundary.
        if self.host.scene_fixed {
            return None;
        }
        if self.fleet.agents.iter().any(|run| {
            run.status == RunState::Running
                && self.fleet.folder_of(run.id).is_some_and(|at| at == path)
        }) {
            return Some(lumen_core::timeutil::now_secs());
        }
        self.agent_status_rows_for_workspace(key)
            .iter()
            .map(|row| row.evidence_observed_at / 1000)
            .max()
            .filter(|at| *at > 0)
    }

    /// CLIs still printing in the shells set aside with another workspace.
    pub(crate) fn parked_cli_marks(&self, path: &Path) -> Vec<(String, AgentMarkState)> {
        // The key below resolves links on disk; skip that for every row when nothing is parked.
        if self.terms.parked_terminals.workspaces.is_empty() {
            return Vec::new();
        }
        let parked = self
            .terms
            .parked_terminals
            .workspaces
            .get(&crate::persist::ws_key(path));
        let mut found = Vec::new();
        for pane in parked.into_iter().flat_map(|panes| panes.values()) {
            let shown = pane.session.iter().map(|s| (s, pane.agent.as_ref()));
            let stashed = pane
                .tabs
                .iter()
                .filter_map(|tab| Some((tab.session.as_ref()?, tab.agent.as_ref())));
            for (session, agent) in shown.chain(stashed) {
                if let Some(agent) = agent
                    && session.exit_info().is_none()
                    && session.quiet_for() < CLI_QUIET
                {
                    found.push((agent.agent.to_owned(), AgentMarkState::Working));
                }
            }
        }
        found
    }

    /// True while a built-in run waits for an approval decision.
    pub(crate) fn agent_run_waiting(&self, id: u32) -> bool {
        self.run_waits_on(&self.chat.approval.gate.pending(), id)
    }

    fn run_waits_on(&self, approvals: &[Arc<PendingApproval>], id: u32) -> bool {
        self.ws.nav.list.scene_waiting.contains(&id)
            || approvals
                .iter()
                .any(|approval| approval.owner == crate::approvals::Owner::Agent(id))
    }

    /// The agents the card shows on its second line, in a stable order: waiting first, then
    /// working, failed and done; agents with the same glyph and state fold into one mark.
    pub(crate) fn workspace_marks(
        &self,
        path: &Path,
        is_active: bool,
        main_waiting: bool,
        unread: Option<&UnreadMark>,
        approvals: &[Arc<PendingApproval>],
    ) -> Vec<AgentMark> {
        let mut found: Vec<(String, AgentMarkState)> = Vec::new();
        for run in &self.fleet.agents {
            if self.fleet.folder_of(run.id).map(PathBuf::as_path) != Some(path) {
                continue;
            }
            let state = match run.status {
                RunState::Running if self.run_waits_on(approvals, run.id) => {
                    AgentMarkState::Waiting
                }
                RunState::Running => AgentMarkState::Working,
                RunState::Done => AgentMarkState::Done,
                RunState::Failed => AgentMarkState::Failed,
                RunState::Cancelled => continue,
            };
            found.push(("lumen".to_owned(), state));
        }
        if is_active {
            if main_waiting {
                found.push((self.models.provider.clone(), AgentMarkState::Waiting));
            } else if self
                .chat
                .turn
                .running()
                .any(|(_, run)| run.cwd == self.ws.cwd)
            {
                found.push((self.models.provider.clone(), AgentMarkState::Working));
            }
            if let (Some(cli), Some(session)) = (
                self.fleet.agent_launch.running_cli(),
                self.terms.term.session.as_ref(),
            ) && self.terms.term.title.is_some()
                && session.exit_info().is_none()
            {
                let state = if session.quiet_for() < CLI_QUIET {
                    AgentMarkState::Working
                } else {
                    AgentMarkState::Done
                };
                found.push((cli.to_owned(), state));
            }
        }
        found.extend(self.parked_cli_marks(path));
        for row in self.agent_status_rows_for_workspace(&path.to_string_lossy()) {
            let Some(dot) = row.dot_state() else {
                continue;
            };
            let state = match dot {
                crate::DotState::NeedsYou => AgentMarkState::Waiting,
                crate::DotState::Working => AgentMarkState::Working,
                crate::DotState::Failed => AgentMarkState::Failed,
                crate::DotState::Done => AgentMarkState::Done,
            };
            found.push((row.agent_type().to_owned(), state));
        }
        if let Some(unread) = unread
            && !found.iter().any(|(glyph, _)| *glyph == unread.glyph)
        {
            found.push((unread.glyph.clone(), AgentMarkState::Done));
        }
        found.sort_by_key(|(_, state)| mark_rank(*state));
        let mut marks: Vec<AgentMark> = Vec::new();
        for (glyph, state) in found {
            if let Some(mark) = marks
                .iter_mut()
                .find(|mark| mark.glyph == glyph && mark.state == state)
            {
                mark.count += 1;
            } else {
                marks.push(AgentMark {
                    glyph,
                    state,
                    count: 1,
                });
            }
        }
        marks
    }

    /// Remember that `glyph`'s agent finished in `cwd` while the user was elsewhere; the card
    /// turns bold until the workspace is opened. Finishing in the open workspace leaves no mark.
    pub(crate) fn mark_workspace_unread(&mut self, cwd: &Path, glyph: &str) {
        let key = lumen_common::paths::canonicalize(cwd)
            .unwrap_or_else(|_| cwd.to_path_buf())
            .to_string_lossy()
            .into_owned();
        let here =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        if here.to_string_lossy() == key {
            return;
        }
        self.ws.nav.list.unread.insert(
            key,
            UnreadMark {
                glyph: glyph.to_owned(),
                at: lumen_core::timeutil::now_secs(),
            },
        );
    }

    /// Workspaces with activity the user has not opened yet.
    pub(crate) fn unread_workspace_count(&self) -> usize {
        self.ws.nav.list.unread.len()
    }

    /// Opening a workspace reads what finished there.
    pub(crate) fn clear_workspace_unread(&mut self, path: &str) {
        self.ws.nav.list.unread.remove(path);
    }

    /// Each project the list holds, hidden ones left out: name, root and the (name, path) of
    /// its workspaces, whatever the list is filtered to.
    pub(crate) fn listed_projects(&self) -> Vec<ListedProject> {
        let hidden = &self.settings_ui().workflow().hidden_repositories;
        self.ws
            .nav
            .list
            .repos
            .iter()
            .filter(|repo| !repo_hidden(hidden, repo))
            .map(|repo| ListedProject {
                name: repo_name(repo),
                root: repo.root.to_string_lossy().into_owned(),
                workspaces: repo
                    .items
                    .iter()
                    .map(|item| {
                        let entry = &item.entry;
                        let name = entry
                            .branch
                            .clone()
                            .unwrap_or_else(|| dir_name(&entry.path));
                        (name, entry.path.to_string_lossy().into_owned())
                    })
                    .collect(),
            })
            .collect()
    }
}
