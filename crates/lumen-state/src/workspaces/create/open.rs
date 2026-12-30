//! Opening the dialog and reacting to what it loads.

use super::*;

impl State {
    /// Open the dialog on the repository the workspace is in (or the first known one).
    pub fn open_new_workspace(&mut self) {
        self.open_new_workspace_in(None, None);
    }

    /// Open the dialog on the project rooted at `root` (a project header's New workspace), and
    /// optionally nest the created worktree under `parent`.
    pub(crate) fn open_new_workspace_in(&mut self, root: Option<&Path>, parent: Option<String>) {
        // A plain folder has no branches to make a worktree from.
        let folder_asked = root.is_some_and(|root| self.is_folder_project(root));
        let mut repos: Vec<PathBuf> = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .filter(|repo| repo.git)
            .map(|repo| repo.root.clone())
            .collect();
        if folder_asked {
            self.status = StatusMessage::error(lumen_i18n::tr(
                "state.msg.open_a_git_repository_to_create_a_workspace",
            ));
            return;
        }
        if repos.is_empty() {
            match worktree_scan::main_checkout(&self.ws.cwd) {
                Ok(root) => repos.push(root),
                Err(_) => {
                    self.status = StatusMessage::error(lumen_i18n::tr(
                        "state.msg.open_a_git_repository_to_create_a_workspace",
                    ));
                    return;
                }
            }
        }
        let position = |wanted: Option<PathBuf>| {
            wanted.and_then(|root| repos.iter().position(|repo| *repo == root))
        };
        let index = position(root.map(Path::to_path_buf))
            .or_else(|| position(worktree_scan::main_checkout(&self.ws.cwd).ok()))
            .unwrap_or(0);
        let agent_on = self.default_agent_id().is_some();
        let state = CreateState {
            repos,
            repo: index,
            parent,
            run_setup: true,
            agent_on,
            ..CreateState::default()
        };
        self.ws.nav.create = state;
        self.ws.nav.overlay = NavOverlay::NewWorkspace;
        self.create_repo_changed();
    }

    /// The repository changed (opened, cycled): reload what depends on it.
    pub(crate) fn create_repo_changed(&mut self) {
        let Some(root) = self.ws.nav.create.root().cloned() else {
            return;
        };
        let hooks = hooks::event_commands(&self.host.data_dir, &root, SETUP_EVENT);
        let settings = repo_config::load(&root);
        let script_trusted = !settings.setup_script.trim().is_empty()
            && repo_config::load_trusted(&self.host.data_dir, &root).is_some();
        {
            let create = &mut self.ws.nav.create;
            create.setup = worktree_scan::setup_summary(&root, hooks.len());
            create.repo_settings = settings.clone();
            create.script_trusted = script_trusted;
            create.presets = settings.sparse_presets.clone();
            create.preset = 0;
            create.branches.clear();
            create.behind.clear();
            // Fetch first unless it was turned off for this repository; the branch job turns
            // it off again when there is no remote.
            create.fetch_base = !self
                .ws
                .nav
                .list
                .prefs
                .fetch_off
                .contains(root.to_string_lossy().as_ref());
            create.link_job = None;
            create.linked = None;
            create.link_error = None;
            create.branch = None;
            create.branch_edited = false;
            create.queued.clear();
            if !create.base_touched {
                create.base.set_text("");
            }
            create.log = Arc::new(Mutex::new(SetupLog::default()));
            create.cancel = Arc::new(AtomicBool::new(false));
            create.also.remove(&root);
        }
        let work_root = root.clone();
        // The repository's own base wins; the Git settings base fills in when it sets none.
        let settings_base = if settings.default_base.trim().is_empty() {
            self.app.settings_ui.workflow.default_base.trim().to_owned()
        } else {
            settings.default_base.trim().to_owned()
        };
        self.ws.nav.create.branches_job = Some((
            root,
            Job::spawn(lumen_i18n::inherit(move || {
                let default = if settings_base.is_empty() {
                    worktree_scan::default_base(&work_root)
                } else {
                    settings_base
                };
                RepoBranches {
                    default,
                    branches: worktree_scan::branches(&work_root),
                    has_remote: worktree_scan::has_remote(&work_root),
                    behind: worktree_scan::behind_counts(&work_root),
                }
            })),
        ));
        self.create_revalidate();
    }

    /// Fill the open dialog from a Linear or Jira issue. With `fetch`, the description and
    /// comments are read and replace `prompt` when they arrive.
    pub(crate) fn seed_tracker_workspace(
        &mut self,
        source: &str,
        key: &str,
        name: &str,
        url: &str,
        prompt: String,
        fetch: bool,
    ) {
        let create = &mut self.ws.nav.create;
        create.name.set_text(name);
        create.name.move_doc_end(false);
        create.prompt.set_text(&prompt);
        create.prompt.move_doc_end(false);
        create.tracker_link = Some(WorkspaceLink {
            kind: LinkRefKind::Issue,
            number: key.to_owned(),
            url: url.to_owned(),
        });
        if fetch {
            let (source, key) = (source.to_owned(), key.to_owned());
            create.tracker_job = Some((
                prompt,
                Job::spawn(lumen_i18n::inherit(move || {
                    let issue = tracker_issue(&source, &key).ok()?;
                    let comments: Vec<(String, String)> = issue
                        .detail
                        .comments
                        .into_iter()
                        .map(|comment| (comment.author, comment.body))
                        .collect();
                    Some(crate::agent_handoff::issue_prompt(
                        &issue.detail.pr.title,
                        &issue.detail.pr.url,
                        &issue.detail.body,
                        &comments,
                    ))
                })),
            ));
        }
        self.create_revalidate();
    }

    /// The issue or pull request the dialog was opened or filled for.
    pub(crate) fn create_links(&self) -> Vec<WorkspaceLink> {
        let create = &self.ws.nav.create;
        let linked = create.linked.as_ref().map(|item| WorkspaceLink {
            kind: match item.kind {
                lumen_integrations::links::LinkKind::Issue => LinkRefKind::Issue,
                lumen_integrations::links::LinkKind::PullRequest => LinkRefKind::Pr,
            },
            number: item.number.to_string(),
            url: item.url.clone(),
        });
        create.tracker_link.iter().cloned().chain(linked).collect()
    }

    pub(crate) fn create_revalidate(&mut self) {
        self.suggest_new_workspace_branch();
        let placement = self.workspace_placement();
        let home = self.home_for_settings();
        let create = &mut self.ws.nav.create;
        create.placement = placement;
        create.home = home;
        create.problem = match create.root() {
            Some(root) => worktree_scan::validate_spec(root, &create.spec()),
            None => Some("No repository".to_owned()),
        };
    }

    /// Keep the branch field showing what the settings would name, until the user types one.
    pub(crate) fn suggest_new_workspace_branch(&mut self) {
        if self.ws.nav.create.branch_edited {
            return;
        }
        let create = &self.ws.nav.create;
        let branch = create.branch.clone().unwrap_or_else(|| {
            match (create.root(), create.name.text().trim()) {
                (Some(root), name) if !name.is_empty() => self.default_branch(root, name),
                _ => String::new(),
            }
        });
        let field = &mut self.ws.nav.create.branch_field;
        if field.text() != branch {
            field.set_text(&branch);
            field.move_doc_end(false);
        }
    }
}
