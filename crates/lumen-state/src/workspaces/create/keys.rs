//! The dialog's controls and keys.

use super::*;

impl State {
    /// Open or close the list of other projects.
    pub fn new_workspace_toggle_also_list(&mut self) {
        self.ws.nav.create.also_open = !self.ws.nav.create.also_open;
    }

    /// Add the project at `root` to the task, or take it out.
    pub fn new_workspace_toggle_also(&mut self, root: &str) {
        let root = PathBuf::from(root);
        let joins = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .any(|repo| repo.git && repo.root == root);
        let create = &mut self.ws.nav.create;
        if create.run.is_some() || !joins {
            return;
        }
        if !create.also.remove(&root) && create.also.len() + 1 < task_group::MAX_MEMBERS {
            create.also.insert(root);
        }
        create.error = None;
    }

    /// Focus `field`, opening the collapsed section or `Create from` source that holds it.
    pub fn new_workspace_focus(&mut self, field: CreateField) {
        let create = &mut self.ws.nav.create;
        match field {
            CreateField::Link => {
                create.from_link = true;
                create.tab = SourceTab::Github;
            }
            CreateField::Name => {
                create.from_link = false;
                if matches!(create.tab, SourceTab::Github | SourceTab::Branch) {
                    create.tab = SourceTab::Smart;
                }
            }
            CreateField::Branch | CreateField::Base | CreateField::Setup => create.advanced = true,
            CreateField::Sparse | CreateField::Queue => {
                create.advanced = true;
                create.more = true;
            }
            CreateField::Prompt => create.agent_on = true,
            CreateField::Repo => {}
        }
        create.focus = field;
    }

    /// Open or close `Advanced`; focus leaves a field that disappears with it.
    pub fn new_workspace_toggle_advanced(&mut self) {
        let create = &mut self.ws.nav.create;
        create.advanced = !create.advanced;
        if !create.shows(create.focus) {
            create.focus = CreateField::Name;
        }
    }

    /// Open or close `More options` (it only exists inside an open `Advanced`).
    pub fn new_workspace_toggle_more(&mut self) {
        let create = &mut self.ws.nav.create;
        create.more = !create.more;
        if !create.shows(create.focus) {
            create.focus = CreateField::Setup;
        }
    }

    /// Pick a `Create from` tab. `Branch` leaves the field as it is and edits the base.
    pub fn new_workspace_set_tab(&mut self, tab: SourceTab) {
        match tab {
            SourceTab::Github => self.new_workspace_focus(CreateField::Link),
            SourceTab::Smart | SourceTab::Name => {
                self.new_workspace_focus(CreateField::Name);
                self.ws.nav.create.tab = tab;
            }
            SourceTab::Branch => {
                self.new_workspace_focus(CreateField::Name);
                self.ws.nav.create.tab = SourceTab::Branch;
            }
        }
    }

    /// Open Settings on the pane that lists run targets (`Run on`).
    pub fn new_workspace_open_targets(&mut self) {
        self.ws.nav.overlay = NavOverlay::None;
        self.show_settings_pane(crate::SettingsPane::Remote);
    }

    /// Open Settings on the agent pane (the sliders beside `Agent`).
    pub fn new_workspace_open_agent_settings(&mut self) {
        self.ws.nav.overlay = NavOverlay::None;
        self.show_settings_pane(crate::SettingsPane::Agent);
    }

    /// Switch between `Blank Terminal` and starting an agent with a prompt.
    #[cfg(test)]
    pub fn new_workspace_toggle_agent(&mut self) {
        let create = &mut self.ws.nav.create;
        create.agent_on = !create.agent_on;
        create.focus = if create.agent_on {
            CreateField::Prompt
        } else {
            CreateField::Name
        };
    }

    /// Open or close the agent list.
    pub fn new_workspace_toggle_agent_menu(&mut self) {
        self.ws.nav.create.agent_menu = !self.ws.nav.create.agent_menu;
    }

    pub fn new_workspace_pick_agent(&mut self, choice: WorkspaceAgent) {
        let create = &mut self.ws.nav.create;
        create.agent_on = choice != WorkspaceAgent::Blank;
        create.agent_cli = match choice {
            WorkspaceAgent::Cli(id) => Some(id),
            WorkspaceAgent::Chat | WorkspaceAgent::Blank => None,
        };
        create.agent_menu = false;
        create.focus = if create.agent_on {
            CreateField::Prompt
        } else {
            CreateField::Name
        };
    }

    pub(crate) fn new_workspace_agent_choices(&self) -> Vec<(WorkspaceAgent, String)> {
        let mut choices = vec![(WorkspaceAgent::Chat, lumen_i18n::tr("newws.agent_chat"))];
        choices.extend(
            self.agent_clis()
                .iter()
                .filter(|cli| {
                    cli.status.installed() && self.fleet.agent_launch.prefs.agent_enabled(cli.id)
                })
                .map(|cli| (WorkspaceAgent::Cli(cli.id.to_owned()), cli.name.to_owned())),
        );
        choices.push((WorkspaceAgent::Blank, lumen_i18n::tr("newws.agent_blank")));
        choices
    }

    /// Keep the dialog open after Create.
    pub fn new_workspace_toggle_create_more(&mut self) {
        self.ws.nav.create.create_more = !self.ws.nav.create.create_more;
    }

    /// Step to the next (`1`) or previous (`-1`) repository.
    pub fn new_workspace_cycle_repo(&mut self, delta: i32) {
        let count = self.ws.nav.create.repos.len();
        if count < 2 || self.ws.nav.create.run.is_some() {
            return;
        }
        let next = (self.ws.nav.create.repo as i32 + delta).rem_euclid(count as i32) as usize;
        self.ws.nav.create.repo = next;
        self.create_repo_changed();
    }

    pub fn new_workspace_toggle_setup(&mut self) {
        if self.ws.nav.create.run.is_none() {
            self.ws.nav.create.run_setup = !self.ws.nav.create.run_setup;
        }
    }

    /// Fetch the base branch from the remote before creating the worktree, or stop fetching.
    pub fn new_workspace_toggle_fetch(&mut self) {
        if self.ws.nav.create.run.is_some() {
            return;
        }
        let on = !self.ws.nav.create.fetch_base;
        self.ws.nav.create.fetch_base = on;
        // Remembered per repository.
        if let Some(root) = self.ws.nav.create.root() {
            let root = root.to_string_lossy().into_owned();
            if on {
                self.ws.nav.list.prefs.fetch_off.remove(&root);
            } else {
                self.ws.nav.list.prefs.fetch_off.insert(root);
            }
            self.save_nav_prefs();
        }
    }

    /// Step through "Full checkout" and the repository's sparse-checkout presets.
    pub fn new_workspace_cycle_sparse(&mut self, delta: i32) {
        if self.ws.nav.create.run.is_some() {
            return;
        }
        let count = self.ws.nav.create.presets.len() as i32 + 1;
        self.ws.nav.create.preset =
            (self.ws.nav.create.preset as i32 + delta).rem_euclid(count) as usize;
        self.create_revalidate();
    }

    /// Add the text of the queue field as the next queued prompt.
    pub fn new_workspace_add_queued_prompt(&mut self) {
        if self.ws.nav.create.run.is_some() {
            return;
        }
        let text = self.ws.nav.create.queue.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if text.chars().count() > MAX_QUEUED_CHARS {
            self.ws.nav.create.error = Some(lumen_i18n::tr_with(
                "korean.msg.a_queued_prompt_must_be_at_most_characte",
                &[("MAX_QUEUED_CHARS", &MAX_QUEUED_CHARS)],
            ));
            return;
        }
        if self.ws.nav.create.queued.len() >= MAX_QUEUED_PROMPTS {
            self.ws.nav.create.error = Some(lumen_i18n::tr_with(
                "korean.msg.at_most_prompts_can_be_queued",
                &[("MAX_QUEUED_PROMPTS", &MAX_QUEUED_PROMPTS)],
            ));
            return;
        }
        self.ws.nav.create.queued.push(text);
        self.ws.nav.create.queue.set_text("");
        self.ws.nav.create.queue.move_doc_end(false);
        self.ws.nav.create.error = None;
    }

    /// The base-branch chip: step to the next (`1`) or previous (`-1`) known branch.
    pub fn new_workspace_cycle_base(&mut self, delta: i32) {
        if self.ws.nav.create.run.is_none() {
            self.create_cycle_base(delta);
            self.create_revalidate();
        }
    }

    /// Step through the known branches for the base field.
    pub(crate) fn create_cycle_base(&mut self, delta: i32) {
        let create = &mut self.ws.nav.create;
        if create.branches.is_empty() {
            return;
        }
        let count = create.branches.len() as i32;
        let next = match create.branches.iter().position(|b| b == create.base.text()) {
            Some(index) => (index as i32 + delta).rem_euclid(count),
            None if delta > 0 => 0,
            None => count - 1,
        } as usize;
        let value = create.branches[next].clone();
        create.base.set_text(&value);
        create.base.move_doc_end(false);
        create.base_touched = true;
    }

    /// Keys while the dialog is open; always consumed.
    pub(crate) fn new_workspace_key(&mut self, key: &KeyInput) {
        if self.ws.nav.create.run.is_some() {
            if matches!(key, KeyInput::Escape) {
                self.cancel_new_workspace_setup();
            }
            return;
        }
        match key {
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Tab => {
                let create = &self.ws.nav.create;
                self.ws.nav.create.focus = create.focus.step(true, |f| create.shows(f));
            }
            KeyInput::BackTab => {
                let create = &self.ws.nav.create;
                self.ws.nav.create.focus = create.focus.step(false, |f| create.shows(f));
            }
            KeyInput::Enter => match self.ws.nav.create.focus {
                CreateField::Link if !self.ws.nav.create.link.text().trim().is_empty() => {
                    self.new_workspace_lookup_link();
                }
                CreateField::Queue if !self.ws.nav.create.queue.text().trim().is_empty() => {
                    self.new_workspace_add_queued_prompt();
                }
                _ => self.submit_new_workspace(),
            },
            _ => self.create_edit_key(key),
        }
    }

    pub(crate) fn create_edit_key(&mut self, key: &KeyInput) {
        if self
            .composer
            .fields
            .kb_focus
            .as_deref()
            .is_some_and(|key| key.ends_with("newws.cancel") || key.ends_with("newws.create"))
        {
            return;
        }
        let focus = self.ws.nav.create.focus;
        match (focus, key) {
            (CreateField::Repo, KeyInput::Left | KeyInput::Up) => self.new_workspace_cycle_repo(-1),
            (CreateField::Repo, KeyInput::Right | KeyInput::Down) => {
                self.new_workspace_cycle_repo(1);
            }
            (CreateField::Setup, KeyInput::Text(text)) if text == " " => {
                self.new_workspace_toggle_setup();
            }
            (CreateField::Setup, KeyInput::Left | KeyInput::Right) => {
                self.new_workspace_toggle_setup();
            }
            (CreateField::Sparse, KeyInput::Left | KeyInput::Up) => {
                self.new_workspace_cycle_sparse(-1);
            }
            (CreateField::Sparse, KeyInput::Right | KeyInput::Down) => {
                self.new_workspace_cycle_sparse(1);
            }
            (CreateField::Sparse, KeyInput::Text(text)) if text == " " => {
                self.new_workspace_cycle_sparse(1);
            }
            (CreateField::Link, _) => {
                if edit_field(&mut self.ws.nav.create.link, key) {
                    self.ws.nav.create.link_error = None;
                    self.ws.nav.create.linked = None;
                    self.ws.nav.create.branch = None;
                    self.create_revalidate();
                }
            }
            (CreateField::Name, _) => {
                if edit_field(&mut self.ws.nav.create.name, key) {
                    self.ws.nav.create.error = None;
                    self.ws.nav.create.branch = None;
                    self.create_revalidate();
                }
            }
            (CreateField::Branch, _) => {
                if edit_field(&mut self.ws.nav.create.branch_field, key) {
                    self.ws.nav.create.branch_edited = true;
                    self.ws.nav.create.error = None;
                    self.create_revalidate();
                }
            }
            (CreateField::Base, KeyInput::Up) => self.create_cycle_base(-1),
            (CreateField::Base, KeyInput::Down) => self.create_cycle_base(1),
            (CreateField::Base, _) => {
                if edit_field(&mut self.ws.nav.create.base, key) {
                    self.ws.nav.create.base_touched = true;
                    self.ws.nav.create.error = None;
                    self.create_revalidate();
                }
            }
            (CreateField::Prompt, KeyInput::Newline) => {
                self.ws.nav.create.prompt.insert_newline();
            }
            (CreateField::Prompt, _) => {
                edit_field(&mut self.ws.nav.create.prompt, key);
            }
            (CreateField::Queue, KeyInput::Newline) => {
                self.new_workspace_add_queued_prompt();
            }
            (CreateField::Queue, key) if edit_field(&mut self.ws.nav.create.queue, key) => {
                self.ws.nav.create.error = None;
            }
            _ => {}
        }
    }

    /// Stop what is running. A worktree still being made is removed again; a setup command is
    /// killed and the worktree stays.
    pub fn cancel_new_workspace_setup(&mut self) {
        if self.ws.nav.create.run.is_some() {
            self.ws.nav.create.cancel.store(true, Ordering::SeqCst);
        }
    }
}
