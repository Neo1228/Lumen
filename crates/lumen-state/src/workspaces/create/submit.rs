//! Creating the workspace and following the run.

use super::*;

impl State {
    /// Create the worktree now (Enter, or the Create button).
    pub fn submit_new_workspace(&mut self) {
        if self.ws.nav.overlay != NavOverlay::NewWorkspace || self.ws.nav.create.run.is_some() {
            return;
        }
        let update_base = self.settings_ui().workflow().update_local_base_branch;
        self.create_revalidate();
        let (root, spec, run_setup, mut queued, prompt) = {
            let create = &mut self.ws.nav.create;
            if let Some(problem) = create.problem.clone() {
                create.error = Some(problem);
                return;
            }
            let Some(root) = create.root().cloned() else {
                return;
            };
            let mut queued = create.queued.clone();
            let pending = create.queue.text().trim().to_owned();
            if !pending.is_empty() && queued.len() < MAX_QUEUED_PROMPTS {
                queued.push(pending);
            }
            let prompt = if create.agent_on {
                create.prompt.text().trim().to_owned()
            } else {
                String::new()
            };
            let spec = create.spec();
            create.error = None;
            create.cancel.store(false, Ordering::SeqCst);
            if let Ok(mut log) = create.log.lock() {
                log.lines.clear();
            }
            (root, spec, create.run_setup, queued, prompt)
        };
        if queued.len() > MAX_QUEUED_PROMPTS {
            queued.truncate(MAX_QUEUED_PROMPTS);
        }
        if !self.ws.nav.create.also.is_empty() {
            self.submit_task(root, spec, run_setup, update_base, queued, prompt);
            return;
        }
        let create = &mut self.ws.nav.create;
        let progress = Arc::new(Mutex::new(if spec.fetch {
            lumen_i18n::tr("korean.msg.fetching_the_base_ref_and_creating_the_w")
        } else {
            lumen_i18n::tr("korean.msg.creating_the_worktree")
        }));
        let worker_progress = Arc::clone(&progress);
        let data_dir = self.host.data_dir.clone();
        let (name, branch) = (spec.name.clone(), spec.branch.clone());
        let log = Arc::clone(&create.log);
        let cancel = Arc::clone(&create.cancel);
        let notice = self.worktree_notice();
        self.ws.nav.create.run = Some(CreateRun {
            job: Job::spawn(lumen_i18n::inherit(move || {
                // Best effort: the workspace is still created when the base cannot be refreshed.
                let stale = update_base
                    .then(|| worktree_scan::update_local_base(&root, &spec.base).err())
                    .flatten();
                create_worker(
                    &root,
                    &spec,
                    run_setup,
                    &data_dir,
                    &worker_progress,
                    &log,
                    &cancel,
                )
                .map(|mut created| {
                    notice.created(&root, &created.path, &spec.branch);
                    created.warnings.extend(stale.map(|err| err.to_string()));
                    created
                })
            })),
            progress,
            started: Instant::now(),
            name,
            branch,
            prompt,
            queued,
        });
    }

    /// Create the same branch in the chosen repository and every other selected one.
    pub(crate) fn submit_task(
        &mut self,
        root: PathBuf,
        spec: CreateSpec,
        run_setup: bool,
        update_base: bool,
        queued: Vec<String>,
        prompt: String,
    ) {
        let prefix = self.task_prefix();
        let settings_base = self.settings_ui().workflow().default_base.trim().to_owned();
        let mut choices = vec![Choice {
            repo: root,
            base: spec.base.clone(),
            default_prefix: prefix.clone(),
            fetch: spec.fetch,
            sparse: spec.sparse.clone(),
            branch: String::new(),
        }];
        choices.extend(self.ws.nav.create.also.iter().map(|repo| {
            let own = repo_config::load(repo).default_base;
            Choice {
                repo: repo.clone(),
                base: if own.trim().is_empty() {
                    settings_base.clone()
                } else {
                    String::new()
                },
                default_prefix: prefix.clone(),
                fetch: !self
                    .ws
                    .nav
                    .list
                    .prefs
                    .fetch_off
                    .contains(repo.to_string_lossy().as_ref()),
                sparse: Vec::new(),
                branch: String::new(),
            }
        }));
        let data_dir = self.host.data_dir.clone();
        let name = spec.name.clone();
        for choice in &mut choices {
            choice.branch = self.task_branch(&choice.repo, &name);
        }
        let branch = spec.branch.clone();
        let create = &mut self.ws.nav.create;
        let progress = Arc::new(Mutex::new(lumen_i18n::tr(
            "korean.msg.creating_the_worktree",
        )));
        let worker_progress = Arc::clone(&progress);
        let log = Arc::clone(&create.log);
        let cancel = Arc::clone(&create.cancel);
        let task_name = name.clone();
        let notice = self.worktree_notice();
        self.ws.nav.create.run = Some(CreateRun {
            job: Job::spawn(lumen_i18n::inherit(move || {
                let group = task_group::plan(
                    &data_dir,
                    &task_name,
                    &choices,
                    &spec.placement,
                    spec.home.as_deref(),
                )
                .map_err(|problems| {
                    problems
                        .iter()
                        .map(problem_text)
                        .collect::<Vec<_>>()
                        .join(" · ")
                })?;
                task_group::begin(&data_dir, &group).map_err(|err| err.to_string())?;
                let report = task_group::run(
                    &data_dir,
                    &task_name,
                    spec.home.as_deref(),
                    &cancel,
                    &mut |member, spec| {
                        // Best effort, as for a single worktree.
                        let stale = update_base
                            .then(|| {
                                worktree_scan::update_local_base(&member.repo, &spec.base).err()
                            })
                            .flatten();
                        if let Ok(mut log) = log.lock() {
                            log.push(&format!("— {} —", member.label));
                        }
                        create_worker(
                            &member.repo,
                            spec,
                            run_setup,
                            &data_dir,
                            &worker_progress,
                            &log,
                            &cancel,
                        )
                        .map(|mut created| {
                            notice.created(&member.repo, &created.path, &spec.branch);
                            created.warnings.extend(stale.map(|err| err.to_string()));
                            Made {
                                path: created.path,
                                warnings: created.warnings,
                            }
                        })
                    },
                )
                .map_err(|err| err.to_string())?;
                task_result(&data_dir, report)
            })),
            progress,
            started: Instant::now(),
            name,
            branch,
            prompt,
            queued,
        });
    }

    pub(crate) fn poll_create(&mut self) -> bool {
        let mut changed = false;
        if let Some((seed, job)) = self.ws.nav.create.tracker_job.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.create.tracker_job = Some((seed, job)),
                JobPoll::Done(Some(prompt)) => {
                    // A prompt the user already edited stays.
                    if self.ws.nav.create.prompt.text() == seed {
                        self.ws.nav.create.prompt.set_text(&prompt);
                        self.ws.nav.create.prompt.move_doc_end(false);
                    }
                    changed = true;
                }
                JobPoll::Done(None) | JobPoll::Lost => changed = true,
            }
        }
        if let Some((root, job)) = self.ws.nav.create.branches_job.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.create.branches_job = Some((root, job)),
                JobPoll::Done(RepoBranches {
                    default,
                    branches,
                    has_remote,
                    behind,
                }) => {
                    if self.ws.nav.create.root() == Some(&root) {
                        self.ws.nav.create.branches = branches;
                        self.ws.nav.create.behind = behind;
                        if !has_remote {
                            self.ws.nav.create.fetch_base = false;
                        }
                        if !self.ws.nav.create.base_touched && self.ws.nav.create.base.is_empty() {
                            self.ws.nav.create.base.set_text(&default);
                            self.ws.nav.create.base.move_doc_end(false);
                            self.create_revalidate();
                        }
                        changed = true;
                    }
                }
                JobPoll::Lost => {}
            }
        }
        if let Some(job) = self.ws.nav.create.link_job.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.create.link_job = Some(job),
                JobPoll::Done(Ok(item)) => {
                    self.apply_linked_item(item);
                    changed = true;
                }
                JobPoll::Done(Err(err)) => {
                    self.ws.nav.create.link_error = Some(lumen_i18n::error_text::localize(&err));
                    changed = true;
                }
                JobPoll::Lost => {
                    self.ws.nav.create.link_error = Some(lumen_i18n::tr(
                        "korean.msg.the_forge_lookup_stopped_unexpectedly",
                    ));
                    changed = true;
                }
            }
        }
        if let Some(run) = self.ws.nav.create.run.take() {
            match run.job.poll() {
                JobPoll::Pending => {
                    self.ws.nav.create.run = Some(run);
                    // The step label and output are shown live.
                    changed = true;
                }
                JobPoll::Done(Ok(created)) => {
                    let incomplete = created.incomplete.clone();
                    self.finish_create(&run.name, &run.branch, &run.prompt, &run.queued, created);
                    if let Some(task) = incomplete {
                        // Some repositories are missing: show them, with retry and roll back.
                        self.open_task_group(&task);
                    }
                    changed = true;
                }
                JobPoll::Done(Err(message)) => {
                    self.ws.nav.create.error = Some(lumen_i18n::error_text::localize(&message));
                    changed = true;
                }
                JobPoll::Lost => {
                    self.ws.nav.create.error =
                        Some(lumen_i18n::tr("korean.msg.creating_the_worktree_failed"));
                    changed = true;
                }
            }
        }
        changed
    }

    /// `Create more`: stay in the dialog with empty fields, ready for the next worktree.
    pub(crate) fn finish_create_more(&mut self, name: &str, branch: &str) {
        let create = &mut self.ws.nav.create;
        create.name.set_text("");
        create.link.set_text("");
        create.prompt.set_text("");
        create.queue.set_text("");
        create.queued.clear();
        create.also.clear();
        create.linked = None;
        create.tracker_link = None;
        create.tracker_job = None;
        create.link_error = None;
        create.branch = None;
        create.error = None;
        create.focus = if create.from_link {
            CreateField::Link
        } else {
            CreateField::Name
        };
        self.create_revalidate();
        self.status = worktree_status(name, branch);
        self.save();
    }

    pub(super) fn finish_create(
        &mut self,
        name: &str,
        branch: &str,
        prompt: &str,
        queued: &[String],
        created: Created,
    ) {
        self.reload_task_groups();
        self.ws.nav.create.also.clear();
        let start_agent = self.ws.nav.create.agent_on;
        let links = self.create_links();
        if !links.is_empty() {
            self.set_workspace_links(&created.path.to_string_lossy(), links);
        }
        if let Some(parent) = self.ws.nav.create.parent.clone() {
            self.nest_workspace(&created.path.to_string_lossy(), &parent);
        }
        self.request_workspace_scan();
        let cli = self.ws.nav.create.agent_cli.clone().filter(|_| start_agent);
        let blank = !start_agent;
        let folder = created.path.clone();
        let mut note = lumen_i18n::tr_with(
            "korean.msg.created_worktree_on_branch",
            &[("cwd", &folder.display()), ("branch", &branch)],
        );
        for warning in &created.warnings {
            note.push_str("\nSetup: ");
            note.push_str(warning);
        }
        let mut prompts: Vec<String> = Vec::new();
        if start_agent && !prompt.is_empty() {
            prompts.push(prompt.to_owned());
        }
        prompts.extend(queued.iter().cloned());
        if self.ws.nav.create.create_more {
            let previous = self.ws.cwd.clone();
            self.finish_create_more(name, branch);
            if let Some(id) = cli {
                // A terminal agent starts in the folder on screen: visit it and come back.
                self.set_workspace(&folder);
                if self.ws.cwd == folder {
                    // A terminal takes one opening message: it carries the follow-ups too.
                    let opening = prompts.join("\n\n");
                    self.launch_agent_cli_with(&id, None, Some(&opening));
                    self.set_workspace(&previous);
                } else if !prompts.is_empty() {
                    self.start_background_chat(name, &folder, note, prompts);
                }
                self.ws.nav.overlay = NavOverlay::NewWorkspace;
            } else if !blank && !prompts.is_empty() {
                self.start_background_chat(name, &folder, note, prompts);
            }
            return;
        }
        self.ws.nav.overlay = NavOverlay::None;
        self.set_workspace(&folder);
        if self.ws.cwd != folder {
            // The switch was refused (an unsaved buffer): the agent still starts over there.
            if !blank && !prompts.is_empty() {
                self.start_background_chat(name, &folder, note, prompts);
            }
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.created_worktree_on_branch_switch_to_it",
                &[("a1", &folder.display()), ("branch", &branch)],
            ));
            return;
        }
        self.new_session();
        if let Some(session) = self.active_session_mut() {
            session.title = format!("Worktree {name}");
            session.updated = lumen_core::timeutil::now_secs();
        }
        if let Some(id) = self.active_session().map(|session| session.id.clone()) {
            self.note_session_home(&id, &folder);
        }
        self.status = worktree_status(name, branch);
        self.push_system(note);
        if let Some(id) = cli {
            let opening = prompts.join("\n\n");
            self.launch_agent_cli_with(&id, None, Some(&opening));
            return;
        }
        if blank {
            self.run_menu_action(crate::menus::MenuAction::OpenTerminalTab);
        }
        if prompts.is_empty() {
            return;
        }
        let first = prompts.remove(0);
        if blank {
            self.prefill_composer(&first);
        } else if self.enter_would_queue() {
            let session = self.active_session().map(|session| session.id.clone());
            if self.queue_prompt(first, session, Vec::new()) {
                self.push_system(lumen_i18n::tr(
                    "state.msg.message_queued_sends_when_this_turn_ends",
                ));
            }
        } else if self.send_prompt_text(&first) {
            self.push_system(lumen_i18n::tr(
                "korean.msg.started_the_agent_with_your_prompt",
            ));
        } else {
            self.prefill_composer(&first);
            self.push_system(lumen_i18n::tr(
                "korean.msg.prompt_is_in_the_composer_press_enter_to",
            ));
        }
        let session = self.active_session().map(|session| session.id.clone());
        let count = prompts.len();
        for queued in prompts {
            self.queue_prompt(queued, session.clone(), Vec::new());
        }
        if count > 0 {
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.queued_will_run_in_order",
                &[
                    ("count", &count),
                    ("a2", &(if count == 1 { "prompt" } else { "prompts" })),
                ],
            ));
        }
        self.save();
    }

    /// A chat for the new worktree that the view does not switch to: its prompts wait in the
    /// queue and run there as soon as no other turn does.
    pub(crate) fn start_background_chat(
        &mut self,
        name: &str,
        folder: &Path,
        note: String,
        prompts: Vec<String>,
    ) {
        let index = self.new_background_session();
        let Some(session) = self.chats.sessions.get_mut(index) else {
            return;
        };
        session.title = format!("Worktree {name}");
        session.messages.push(crate::model::Msg::system(note));
        let id = session.id.clone();
        self.note_session_home(&id, folder);
        for prompt in prompts {
            self.queue_prompt(prompt, Some(id.clone()), Vec::new());
        }
        self.drain_pending_prompt();
        self.save();
    }

    /// Scenes: fix the branch list and setup facts so a snapshot never waits on git.
    pub(crate) fn freeze_new_workspace_for_scene(&mut self, branches: &[&str], hooks: usize) {
        let create = &mut self.ws.nav.create;
        create.branches_job = None;
        create.branches = branches.iter().map(|b| (*b).to_owned()).collect();
        create.setup = SetupSummary {
            include_entries: 2,
            hook_commands: hooks,
            include_globs: 1,
            sparse_presets: 1,
            setup_script: true,
        };
        create.script_trusted = true;
        create.presets = vec![SparsePreset {
            name: "Frontend".to_owned(),
            paths: vec!["apps/web".to_owned(), "packages/ui".to_owned()],
        }];
        create.problem = None;
    }

    pub(crate) fn create_pending(&self) -> bool {
        self.ws.nav.create.run.is_some()
            || self.ws.nav.create.branches_job.is_some()
            || self.ws.nav.create.link_job.is_some()
            || self.ws.nav.create.tracker_job.is_some()
    }
}
