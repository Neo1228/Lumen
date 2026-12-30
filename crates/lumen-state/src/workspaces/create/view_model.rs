//! What the dialog shows.

use super::*;

impl State {
    /// The dialog as drawn; `None` while it is closed.
    pub fn new_workspace_view(&self) -> Option<NewWorkspaceView> {
        if self.ws.nav.overlay != NavOverlay::NewWorkspace {
            return None;
        }
        let create = &self.ws.nav.create;
        let root = create.root()?;
        let destination = create
            .spec()
            .destination(root)
            .map(|path| {
                lumen_common::paths::tilde_display(&path, lumen_common::host::home_dir().as_deref())
            })
            .unwrap_or_default();
        let progress = create
            .run
            .as_ref()
            .and_then(|run| {
                let text = run.progress.lock().ok()?.clone();
                let seconds = run.started.elapsed().as_secs();
                Some(format!("{text} {}:{:02}", seconds / 60, seconds % 60))
            })
            .unwrap_or_default();
        let preset_label = if create.preset == 0 {
            lumen_i18n::tr("korean.msg.full_checkout")
        } else {
            create
                .presets
                .get(create.preset - 1)
                .map(|preset| {
                    let paths = preset.paths.join(", ");
                    format!("{} — {}", preset.name, paths)
                })
                .unwrap_or_else(|| "Full checkout".to_owned())
        };
        let log = create
            .log
            .lock()
            .ok()
            .map(|log| log.recent(LOG_LINES_SHOWN))
            .unwrap_or_default();
        Some(NewWorkspaceView {
            repo_name: root
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
            repo_path: lumen_common::paths::tilde_display(
                root,
                lumen_common::host::home_dir().as_deref(),
            ),
            repo_count: create.repos.len(),
            link: FieldView::of(&create.link),
            link_status: create.linked.as_ref().map(LinkedItem::label),
            link_error: create.link_error.clone(),
            linking: create.link_job.is_some(),
            name: FieldView::of(&create.name),
            base: FieldView::of(&create.base),
            prompt: FieldView::of(&create.prompt),
            queue: FieldView::of(&create.queue),
            queued: create.queued.clone(),
            focus: create.focus,
            advanced_open: create.advanced,
            more_open: create.more,
            from_link: create.from_link,
            tab: create.tab,
            agent_on: create.agent_on,
            agent_cli: create.agent_cli.clone(),
            agent_menu: create.agent_menu,
            agent_choices: self.new_workspace_agent_choices(),
            create_more: create.create_more,
            branch: create.branch(),
            branch_field: FieldView::of(&create.branch_field),
            destination,
            branch_count: create.branches.len(),
            preset_label,
            preset_count: create.presets.len(),
            fetch_base: create.fetch_base,
            base_behind: (!create.fetch_base)
                .then(|| create.behind.get(create.base.text().trim()).copied())
                .flatten()
                .filter(|count| *count > 0),
            include_entries: create.setup.include_entries,
            include_globs: create.setup.include_globs,
            hook_commands: create.setup.hook_commands,
            setup_script: create.setup.setup_script,
            script_trusted: create.script_trusted,
            run_setup: create.run_setup,
            error: create.error.clone(),
            problem: create.problem.clone(),
            creating: create.run.is_some(),
            progress,
            log,
            cancelling: create.cancel.load(Ordering::SeqCst),
            also: self.also_projects(),
            also_open: create.also_open,
        })
    }

    /// Every other project of the sidebar, with what the task would create in the chosen ones.
    pub(crate) fn also_projects(&self) -> Vec<AlsoProject> {
        let create = &self.ws.nav.create;
        let Some(primary) = create.root() else {
            return Vec::new();
        };
        let name = create.name.text().trim().to_owned();
        let home = lumen_common::host::home_dir();
        self.ws
            .nav
            .list
            .repos
            .iter()
            .filter(|repo| repo.root != *primary)
            .map(|repo| {
                let selected = create.also.contains(&repo.root);
                let (detail, failed) = if !repo.git {
                    (lumen_i18n::tr("task.dialog.not_git"), true)
                } else if selected && !name.is_empty() {
                    let spec = CreateSpec {
                        name: name.clone(),
                        branch: self.task_branch(&repo.root, &name),
                        placement: create.placement.clone(),
                        home: create.home.clone(),
                        ..CreateSpec::default()
                    };
                    let path = spec.destination(&repo.root).unwrap_or_default();
                    if path.exists() {
                        let problem = Problem {
                            label: String::new(),
                            kind: ProblemKind::FolderExists(path),
                        };
                        (problem_text(&problem), true)
                    } else {
                        let path = lumen_common::paths::tilde_display(&path, home.as_deref());
                        (format!("{} · {path}", spec.branch), false)
                    }
                } else {
                    (
                        lumen_common::paths::tilde_display(&repo.root, home.as_deref()),
                        false,
                    )
                };
                AlsoProject {
                    name: repo
                        .root
                        .file_name()
                        .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                    root: repo.root.to_string_lossy().into_owned(),
                    selected,
                    git: repo.git,
                    detail,
                    failed,
                }
            })
            .collect()
    }

    /// The branch `repo` gets in a task across projects: the typed one, else its default.
    pub(crate) fn task_branch(&self, repo: &Path, name: &str) -> String {
        if self.ws.nav.create.branch_edited {
            self.ws.nav.create.branch()
        } else {
            self.default_branch(repo, name)
        }
    }

    /// The branch prefix of the Git settings; a repository's own setting wins over it.
    pub(crate) fn task_prefix(&self) -> String {
        let user = self
            .settings_ui()
            .git()
            .user()
            .to_lowercase()
            .replace(' ', "-");
        self.settings_ui().workflow().branch_prefix_for(&user)
    }

    /// The branch a new worktree of `repo` named `name` gets, from the New workspace dialog and
    /// `/worktree new` alike: the repository's own prefix, else the branch name pattern, else
    /// the Git settings prefix.
    pub(crate) fn default_branch(&self, repo: &Path, name: &str) -> String {
        let own = repo_config::load(repo).branch_prefix;
        if !own.is_empty() {
            return format!("{own}{name}");
        }
        let user = self
            .settings_ui()
            .git()
            .user()
            .to_lowercase()
            .replace(' ', "-");
        let date = crate::pane_prefs::ymd(lumen_core::timeutil::now_secs());
        self.pane_prefs()
            .branch_from_template(name, &date, &user)
            .unwrap_or_else(|| format!("{}{name}", self.task_prefix()))
    }

    /// Scenes: open the other-projects list with the first two git projects chosen.
    pub(crate) fn seed_scene_task_choices(&mut self) {
        // One more repository and one plain folder, so both kinds of row are drawn.
        for (root, git) in [("/work/harbor-web", true), ("/work/notes", false)] {
            self.ws.nav.list.repos.push(super::super::list::ScanRepo {
                root: PathBuf::from(root),
                base: "main".to_owned(),
                hidden: Vec::new(),
                git,
                extras: Default::default(),
                items: Vec::new(),
            });
        }
        let primary = self.ws.nav.create.root().cloned();
        let others: BTreeSet<PathBuf> = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .filter(|repo| repo.git && Some(&repo.root) != primary.as_ref())
            .take(2)
            .map(|repo| repo.root.clone())
            .collect();
        self.ws.nav.create.also = others;
        self.ws.nav.create.also_open = true;
    }
}
