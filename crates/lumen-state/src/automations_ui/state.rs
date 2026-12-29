//! State actions of the Automations page.

use super::*;

impl State {
    /// Open the Automations page.
    pub fn open_automations_page(&mut self) {
        self.note_feature("automations");
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.route_to_page(crate::PageKind::Automations);
        self.set_focus(FocusArea::Chat);
        self.save();
    }

    /// Reload definitions from disk (the page's refresh button).
    pub fn refresh_automations(&mut self) {
        self.automation.automations = lumen_workspace::automations::load(&self.host.data_dir);
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.automations_refreshed"));
    }

    pub fn automation_tab(&self) -> AutomationTab {
        self.pages.automations.tab
    }

    pub fn set_automation_tab(&mut self, tab: AutomationTab) {
        self.pages.automations.tab = tab;
        self.pages.automations.delete_target = None;
    }

    /// Display name of an automation by id (the id itself when it is gone).
    pub fn automation_name(&self, id: &str) -> String {
        self.automation
            .automations
            .items
            .iter()
            .find(|item| item.id == id)
            .map_or_else(|| id.to_owned(), |item| item.name.clone())
    }

    pub fn automation_selected(&self) -> Option<&str> {
        self.pages.automations.selected.as_deref()
    }

    pub fn automation_select(&mut self, id: Option<String>) {
        self.pages.automations.selected = id;
    }

    pub fn automation_query(&self) -> &str {
        &self.pages.automations.query
    }

    /// Saved automations matching the page search query (name, schedule, workspace, prompt).
    pub fn automation_rows(&self) -> Vec<Automation> {
        let query = self.pages.automations.query.trim().to_lowercase();
        self.automation
            .automations
            .items
            .iter()
            .filter(|item| {
                query.is_empty()
                    || item.name.to_lowercase().contains(&query)
                    || item.workspace.to_lowercase().contains(&query)
                    || item.schedule.to_lowercase().contains(&query)
                    || item.prompt.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    pub fn automation_editor_open(&self) -> bool {
        self.pages.automations.editor.is_some()
    }

    pub fn automation_editor(&self) -> Option<&AutomationDraft> {
        self.pages.automations.editor.as_ref()
    }

    pub fn automation_editor_open_create(&mut self) {
        self.pages.automations.editor = Some(AutomationDraft::new(&self.ws.cwd));
        self.pages.automations.selected = None;
    }

    pub fn automation_editor_open_edit(&mut self, id: &str) {
        let Some(item) = self
            .automation
            .automations
            .items
            .iter()
            .find(|item| item.id == id)
            .cloned()
        else {
            return;
        };
        let mut draft = AutomationDraft::new(&self.ws.cwd);
        draft.id = Some(item.id.clone());
        draft.name = field(&item.name);
        draft.prompt = multi_field();
        draft.prompt.set_text(&item.prompt);
        draft.prompt.move_doc_end(false);
        draft.workspace = field(&item.workspace);
        draft.precheck = field(&item.precheck);
        let (zone, catchup, cron) = split_schedule(&item.schedule);
        let (preset, hour, minute, weekday) = preset_from_cron(&cron);
        draft.opened_zone = zone.clone();
        draft.timezone = zone;
        draft.catchup = catchup;
        draft.preset = preset;
        draft.weekday = weekday;
        draft.show_clock(hour, minute, preset == AutomationPreset::Hourly);
        if preset == AutomationPreset::Custom {
            draft.custom = field(&cron);
        }
        draft.fresh_worktree = item.fresh_worktree;
        draft.agent = item.agent.clone();
        self.pages.automations.editor = Some(draft);
        self.pages.automations.selected = Some(item.id);
    }

    pub fn automation_editor_close(&mut self) {
        self.pages.automations.editor = None;
    }

    pub fn automation_editor_draft_mut(&mut self) -> Option<&mut AutomationDraft> {
        self.pages.automations.editor.as_mut()
    }

    pub fn automation_editor_set_preset(&mut self, preset: AutomationPreset) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            let previous = draft.preset;
            draft.preset = preset;
            draft.error = None;
            if preset == AutomationPreset::Custom {
                let unedited =
                    draft.custom.is_empty() || draft.custom.text() == draft.custom_seed.as_str();
                if unedited {
                    let (hour, minute) = draft.clock().unwrap_or((draft.hour, 0));
                    let seed = match previous {
                        AutomationPreset::Hourly => format!("{minute} * * * *"),
                        AutomationPreset::Weekdays => format!("{minute} {hour} * * 1-5"),
                        AutomationPreset::Weekly => {
                            format!("{minute} {hour} * * {}", draft.weekday)
                        }
                        _ => format!("{minute} {hour} * * *"),
                    };
                    draft.custom.set_text(&seed);
                    draft.custom.move_doc_end(false);
                    draft.custom_seed = seed;
                }
                return;
            }
            let minute_only = preset == AutomationPreset::Hourly;
            if minute_only != draft.minute_only
                && let Some((hour, minute)) = draft.clock()
            {
                draft.show_clock(hour, minute, minute_only);
            } else {
                draft.minute_only = minute_only;
            }
        }
    }

    pub fn automation_editor_set_timezone(&mut self, zone: &str) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.timezone = zone.to_owned();
            draft.error = None;
        }
    }

    /// The time zones the editor offers: the host's, [`AUTOMATION_ZONES`] and the one the
    /// schedule was opened with.
    #[must_use]
    pub fn automation_zone_options(&self) -> Vec<String> {
        let mut zones: Vec<String> = lumen_workspace::automations::local_zone_name()
            .into_iter()
            .filter(|zone| !AUTOMATION_ZONES.contains(&zone.as_str()))
            .collect();
        zones.extend(AUTOMATION_ZONES.iter().map(|zone| (*zone).to_owned()));
        if let Some(draft) = self.pages.automations.editor.as_ref()
            && !zones.contains(&draft.opened_zone)
        {
            zones.push(draft.opened_zone.clone());
        }
        zones
    }

    /// The draft's time zone (empty without an open editor).
    #[must_use]
    pub fn automation_editor_timezone(&self) -> String {
        self.pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.timezone.clone())
            .unwrap_or_default()
    }

    /// The draft's agent id (empty: Lumen chat).
    #[must_use]
    pub fn automation_editor_agent(&self) -> String {
        self.pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.agent.clone())
            .unwrap_or_default()
    }

    pub fn automation_editor_set_agent(&mut self, agent: &str) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.agent = agent.to_owned();
            draft.error = None;
        }
    }

    /// Step the time zone through [`Self::automation_zone_options`].
    pub fn automation_editor_cycle_timezone(&mut self, delta: i32) {
        let zones = self.automation_zone_options();
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            let current = zones
                .iter()
                .position(|zone| *zone == draft.timezone)
                .unwrap_or(0) as i32;
            let next = (current + delta).rem_euclid(zones.len() as i32) as usize;
            if let Some(zone) = zones.get(next) {
                draft.timezone.clone_from(zone);
            }
            draft.error = None;
        }
    }

    pub fn automation_editor_set_catchup(&mut self, catchup: CatchUp) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.catchup = catchup;
            draft.error = None;
        }
    }

    /// Agent choices for the editor: Lumen chat (empty id) first, then every installed agent CLI
    /// (and the draft's current agent, so a CLI that went missing is still shown).
    pub fn automation_agent_options(&self) -> Vec<(String, String)> {
        let current = self
            .pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.agent.clone())
            .unwrap_or_default();
        let mut out = vec![(
            String::new(),
            lumen_i18n::tr("chat_agents.automations.agent_chat"),
        )];
        for cli in self.agent_clis() {
            if cli.status.path().is_some() || cli.id == current {
                out.push((cli.id.to_owned(), cli.name.to_owned()));
            }
        }
        out
    }

    /// Label of the draft's agent.
    pub fn automation_editor_agent_label(&self) -> String {
        let agent = self
            .pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.agent.as_str())
            .unwrap_or_default();
        self.automation_agent_options()
            .into_iter()
            .find(|(id, _)| id == agent)
            .map_or_else(|| agent.to_owned(), |(_, label)| label)
    }

    pub fn automation_editor_cycle_agent(&mut self, delta: i32) {
        let options = self.automation_agent_options();
        let Some(draft) = self.pages.automations.editor.as_mut() else {
            return;
        };
        let at = options
            .iter()
            .position(|(id, _)| *id == draft.agent)
            .unwrap_or(0);
        let len = options.len().max(1) as i32;
        let next = (at as i32 + delta).rem_euclid(len) as usize;
        if let Some((id, _)) = options.get(next) {
            draft.agent = id.clone();
        }
        draft.error = None;
    }

    pub fn automation_editor_set_fresh_worktree(&mut self, fresh: bool) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.fresh_worktree = fresh;
        }
    }

    pub fn automation_editor_toggle_fresh_worktree(&mut self) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.fresh_worktree = !draft.fresh_worktree;
        }
    }

    pub fn automation_editor_set_weekday(&mut self, weekday: u8) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.weekday = weekday.min(6);
        }
    }

    /// Adjust the editor's time by `delta` minutes: the minute alone for Hourly, else the
    /// clock time. Both wrap.
    pub fn automation_editor_step_time(&mut self, delta_minutes: i32) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            let (hour, minute) = draft.clock().unwrap_or((draft.hour, 0));
            if draft.minute_only {
                let minute = (minute as i32 + delta_minutes).rem_euclid(60) as u32;
                draft.show_clock(hour, minute, true);
            } else {
                let total = (hour as i32 * 60 + minute as i32 + delta_minutes).rem_euclid(24 * 60);
                draft.show_clock((total / 60) as u32, (total % 60) as u32, false);
            }
            draft.error = None;
        }
    }

    /// Save the open editor draft (create or update), closing the dialog on success.
    pub fn automation_editor_save(&mut self) {
        let Some(draft) = self.pages.automations.editor.as_mut() else {
            return;
        };
        if draft.preset != AutomationPreset::Custom && draft.clock().is_none() {
            draft.error = Some(lumen_i18n::tr(if draft.minute_only {
                "fixup.depth.automation.bad_minute"
            } else {
                "fixup.depth.automation.bad_time"
            }));
            draft.field = AutomationField::Time;
            return;
        }
        let name = draft.name.text().to_owned();
        let prompt = draft.prompt.text().to_owned();
        let workspace = draft.workspace.text().to_owned();
        let precheck = draft.precheck.text().to_owned();
        let schedule = draft.schedule_text();
        let fresh = draft.fresh_worktree;
        let agent = draft.agent.clone();
        let editing = draft.id.clone();
        let result = match &editing {
            Some(id) => lumen_workspace::automations::update(
                &mut self.automation.automations,
                id,
                &name,
                &schedule,
                &workspace,
                &prompt,
                &precheck,
                fresh,
            ),
            None => lumen_workspace::automations::add_with_options(
                &mut self.automation.automations,
                &name,
                &schedule,
                &workspace,
                &prompt,
                &precheck,
                fresh,
            ),
        }
        .and_then(|mut item| {
            lumen_workspace::automations::set_agent(
                &mut self.automation.automations,
                &item.id,
                &agent,
            )?;
            item.agent = agent.clone();
            lumen_workspace::automations::save(&self.automation.automations)?;
            Ok(item)
        });
        match result {
            Ok(item) => {
                self.pages.automations.editor = None;
                self.pages.automations.delete_target = None;
                self.pages.automations.tab = AutomationTab::Automations;
                self.pages.automations.selected = Some(item.id.clone());
                // A new automation is saved off; say so, or it looks scheduled.
                self.status = StatusMessage::success(lumen_i18n::tr_args(
                    if item.enabled {
                        "state.msg.automation_saved_name"
                    } else {
                        "fixup.depth.automation.saved_off"
                    },
                    &[("name", lumen_i18n::Arg::Str(&item.name))],
                ));
                self.save();
            }
            Err(err) => {
                if let Some(draft) = self.pages.automations.editor.as_mut() {
                    draft.error = Some(lumen_i18n::error_text::localize(&err.to_string()));
                }
            }
        }
    }

    /// Ask for confirmation before deleting `id`; the page draws the confirmation dialog.
    pub fn automation_request_delete(&mut self, id: &str) {
        self.pages.automations.delete_target = Some(id.to_owned());
        if !self.settings_ui().prefs().confirm_delete_automation {
            self.automation_confirm_delete();
        }
    }

    pub fn automation_delete_target(&self) -> Option<&str> {
        self.pages.automations.delete_target.as_deref()
    }

    pub fn automation_cancel_delete(&mut self) {
        self.pages.automations.delete_target = None;
    }

    pub fn automation_confirm_delete(&mut self) {
        let Some(id) = self.pages.automations.delete_target.take() else {
            return;
        };
        match lumen_workspace::automations::remove(&mut self.automation.automations, &id)
            .and_then(|()| lumen_workspace::automations::save(&self.automation.automations))
        {
            Ok(()) => {
                if self.pages.automations.selected.as_deref() == Some(id.as_str()) {
                    self.pages.automations.selected = None;
                }
                self.status = StatusMessage::success(lumen_i18n::tr_args(
                    "state.msg.automation_deleted_id",
                    &[("id", lumen_i18n::Arg::Str(&id))],
                ));
                self.save();
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.automation_error_err",
                    &[("err", lumen_i18n::Arg::Str(&err.to_string()))],
                ))
            }
        }
    }

    /// Run history newest first, resolved with automation names and launch workspaces.
    pub fn automation_runs(&self) -> Vec<AutomationRunRow> {
        lumen_workspace::automations::history(&self.host.data_dir, 100)
            .into_iter()
            .rev()
            .map(|run| {
                let status_label = status_label(&run.status);
                let item = self
                    .automation
                    .automations
                    .items
                    .iter()
                    .find(|item| item.id == run.automation_id);
                let name = item.map_or_else(|| run.automation_id.clone(), |item| item.name.clone());
                let workspace = match item {
                    Some(item) => {
                        lumen_workspace::automations::workspace_for_run(item, &run.detail)
                    }
                    None => String::new(),
                };
                AutomationRunRow {
                    run,
                    name,
                    workspace,
                    status_label,
                }
            })
            .collect()
    }

    /// True while an automation precheck/run job is in flight (the Rerun action waits).
    pub fn automation_rerunning(&self) -> bool {
        self.automation.automation_job.is_some()
    }

    /// Rerun a recorded automation from its run row. Missing automations or workspaces surface
    /// the same inline error as Run now instead of failing silently.
    pub fn automation_run_rerun(&mut self, index: usize) -> bool {
        if self.automation_rerunning() {
            return false;
        }
        let runs = self.automation_runs();
        let Some(row) = runs.get(index) else {
            return false;
        };
        let id = row.run.automation_id.clone();
        if !self
            .automation
            .automations
            .items
            .iter()
            .any(|item| item.id == id)
        {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.automation_error_err",
                &[(
                    "err",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&lumen_i18n::tr(
                        "fixup.automations.run.automation_missing",
                    ))),
                )],
            ));
            return false;
        }
        self.run_automation_now(&id);
        true
    }

    /// Open the workspace a recorded run launched in (or its configured workspace).
    pub fn automation_run_open(&mut self, index: usize) -> bool {
        let runs = self.automation_runs();
        let Some(row) = runs.get(index) else {
            return false;
        };
        if row.workspace.is_empty() || !Path::new(&row.workspace).is_dir() {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.that_run_workspace_is_no_longer_available",
            ));
            return false;
        }
        self.close_page();
        self.open_workspace_row(&row.workspace);
        true
    }

    /// Editing keys for the open Automations page; true when consumed.
    pub(crate) fn automation_page_key(&mut self, key: &KeyInput) -> bool {
        if self.pages.automations.editor.is_none() && self.pages.automations.delete_target.is_none()
        {
            return false;
        }
        if matches!(key, KeyInput::Escape) {
            if self.pages.automations.editor.is_some() {
                self.pages.automations.editor = None;
            } else {
                self.pages.automations.delete_target = None;
            }
            return true;
        }
        let Some(draft) = self.pages.automations.editor.as_mut() else {
            return true;
        };
        let focused = draft.field;
        crate::composer_field::field::edit_field_key(draft.field_mut(focused), key)
    }

    /// Resolve a view key like `automation.field.name` to the open draft's field.
    pub(crate) fn automation_field_key(key: &str) -> Option<AutomationField> {
        let slug = key.strip_prefix("automation.field.")?;
        AutomationField::from_slug(slug)
    }

    pub fn automation_editor_field(&self, field: AutomationField) -> Option<&TextField> {
        self.pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.field(field))
    }

    pub fn automation_editor_field_mut(
        &mut self,
        field: AutomationField,
    ) -> Option<&mut TextField> {
        self.pages
            .automations
            .editor
            .as_mut()
            .map(|draft| draft.field_mut(field))
    }

    pub fn automation_editor_focus_field(&mut self, field: AutomationField) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.field = field;
        }
    }
}
