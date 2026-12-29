//! Agents page actions: detection, editing and saving per-agent settings.

use super::*;

impl State {
    /// The catalog rows, in catalog order.
    pub fn agent_clis(&self) -> &[AgentCli] {
        &self.fleet.agent_launch.clis
    }

    pub fn agent_catalog_open(&self) -> bool {
        self.fleet.agent_launch.catalog_open
    }

    pub fn agent_detection_running(&self) -> bool {
        self.fleet.agent_launch.detecting
    }

    /// The settings field being edited: `(agent id, field, buffer)`. The IME preedit follows it.
    pub fn agent_editing(&self) -> Option<(&str, AgentField, &str)> {
        self.fleet.agent_launch.editing.as_ref().map(|(id, field)| {
            (
                id.as_str(),
                *field,
                self.fleet.agent_launch.edit_field.text(),
            )
        })
    }

    /// The editing state of the active catalog field, when it is `field`.
    pub(crate) fn agent_edit_field(&self, field: AgentField) -> Option<&TextField> {
        let (_, active) = self.fleet.agent_launch.editing.as_ref()?;
        (*active == field).then_some(&self.fleet.agent_launch.edit_field)
    }

    pub(crate) fn agent_edit_field_mut(&mut self, field: AgentField) -> Option<&mut TextField> {
        let active = self
            .fleet
            .agent_launch
            .editing
            .as_ref()
            .map(|(_, field)| *field)?;
        if active != field {
            return None;
        }
        Some(&mut self.fleet.agent_launch.edit_field)
    }

    pub fn agent_editing_active(&self) -> bool {
        self.fleet.agent_launch.editing.is_some()
    }

    /// Scroll offset of the catalog overlay's list, in pixels.
    pub fn agent_catalog_scroll(&self) -> f32 {
        self.fleet.agent_launch.catalog_scroll
    }

    /// Put the catalog list at `offset` pixels.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_agent_catalog_scroll_for_test(&mut self, offset: f32) {
        self.fleet.agent_launch.catalog_scroll = offset;
    }

    /// Wheel over the catalog overlay: scroll the list and keep the event from the page behind it.
    pub(crate) fn agent_catalog_wheel(&mut self, delta: f32) -> bool {
        if !self.fleet.agent_launch.catalog_open {
            return false;
        }
        // Room for every catalog row and every registry row; the view clamps to what it shows.
        let max = 14_000.0;
        self.fleet.agent_launch.catalog_scroll =
            (self.fleet.agent_launch.catalog_scroll - delta).clamp(0.0, max);
        true
    }

    /// Open the launcher overlay: start detection when it has not run and rescan workspace sessions.
    pub fn open_agent_catalog(&mut self) {
        self.fleet.agent_launch.catalog_open = true;
        self.fleet.agent_launch.expanded = None;
        self.fleet.agent_launch.editing = None;
        self.fleet.agent_launch.edit_field.set_text("");
        self.fleet.agent_launch.catalog_scroll = 0.0;
        self.palette.picker = PickerKind::None;
        self.chats.searching = false;
        if self.fleet.agent_launch.detect_job.is_none()
            && !self
                .fleet
                .agent_launch
                .clis
                .iter()
                .any(|row| row.status.installed())
        {
            self.refresh_agent_clis();
        }
        self.refresh_agent_sessions();
    }

    pub fn close_agent_catalog(&mut self) {
        self.fleet.agent_launch.catalog_open = false;
        self.fleet.agent_launch.editing = None;
        self.fleet.agent_launch.edit_field.set_text("");
        self.fleet.agent_launch.expanded = None;
        self.fleet.agent_launch.catalog_scroll = 0.0;
    }

    /// Take the saved per-agent settings from disk again, keeping what detection found.
    pub(crate) fn reload_catalog(&mut self) {
        let file = load_catalog_file(&self.fleet.agent_launch.data_dir.join(AGENT_CATALOG_FILE));
        for row in &mut self.fleet.agent_launch.clis {
            let status = row.status.clone();
            *row = AgentCli::from_spec(row.spec, saved_prefs(&file, row.spec));
            row.status = status;
        }
    }

    /// Start (or restart) detection of every catalog CLI off the UI thread.
    pub fn refresh_agent_clis(&mut self) {
        for row in &mut self.fleet.agent_launch.clis {
            row.status = AgentCliStatus::Checking;
        }
        self.fleet.agent_launch.detecting = true;
        #[cfg(test)]
        if let Some(path) = self.fleet.agent_launch.detect_path_override.clone() {
            self.fleet.agent_launch.detect_job = Some(Job::spawn(move || {
                let found =
                    lumen_agents::cli_status::detect_clis_in(&path, &[], Duration::from_secs(30));
                lumen_agents::plugin::all_specs()
                    .iter()
                    .map(|spec| spec.id)
                    .zip(found)
                    .collect()
            }));
            return;
        }
        let specs: Vec<&'static AgentSpec> = self
            .fleet
            .agent_launch
            .clis
            .iter()
            .map(|row| row.spec)
            .collect();
        self.fleet.agent_launch.detect_job = Some(Job::spawn(move || detect_clis(&specs)));
    }

    /// Make the catalog rows match the agents plugins contribute: add rows for new entries,
    /// drop rows of removed ones, and detect the new programs. Returns true when rows changed.
    pub(crate) fn sync_plugin_agent_rows(
        &mut self,
        entries: &[lumen_agents::plugin::PluginAgent],
    ) -> bool {
        let holder = self.fleet.agent_launch.data_dir.display().to_string();
        if !lumen_agents::plugin::set_plugin_agents(&holder, entries)
            && self
                .fleet
                .agent_launch
                .clis
                .iter()
                .filter(|row| row.id.starts_with("plugin/"))
                .count()
                == entries.len()
        {
            return false;
        }
        let file = load_catalog_file(&self.fleet.agent_launch.data_dir.join(AGENT_CATALOG_FILE));
        let wanted = lumen_agents::plugin::plugin_specs_of(&holder);
        let mut rows: Vec<AgentCli> = std::mem::take(&mut self.fleet.agent_launch.clis)
            .into_iter()
            .filter(|row| !row.id.starts_with("plugin/"))
            .collect();
        let before = rows.len();
        for spec in wanted {
            rows.push(AgentCli::from_spec(spec, file.agents.get(spec.id)));
        }
        let added = rows.len() > before;
        self.fleet.agent_launch.clis = rows;
        if added || self.fleet.agent_launch.detect_job.is_some() {
            self.refresh_agent_clis();
        }
        true
    }

    /// Begin editing one settings field; the value starts in a buffer committed by Enter.
    pub fn begin_agent_edit(&mut self, id: &str, field: AgentField) {
        let Some(row) = self.agent_cli(id) else {
            return;
        };
        if row.id != id {
            return;
        }
        let value = match field {
            AgentField::Command => row.command.clone(),
            AgentField::Args => row.args.clone(),
            AgentField::Env => row.env.clone(),
            AgentField::Prompt => row.prompt.clone(),
        };
        self.fleet.agent_launch.editing = Some((id.to_owned(), field));
        self.fleet.agent_launch.edit_field.set_text(&value);
        self.fleet.agent_launch.edit_field.move_doc_end(false);
        self.fleet.agent_launch.expanded = Some(id.to_owned());
    }

    pub fn cancel_agent_edit(&mut self) {
        self.fleet.agent_launch.editing = None;
        self.fleet.agent_launch.edit_field.set_text("");
    }

    /// Commit the edited buffer through the field's setter. On a validation error the editor
    /// stays open so the text can be fixed.
    pub(crate) fn commit_agent_edit(&mut self) -> bool {
        let Some((id, field)) = self.fleet.agent_launch.editing.clone() else {
            return true;
        };
        let text = self.fleet.agent_launch.edit_field.text().to_owned();
        let ok = match field {
            AgentField::Command => self.set_agent_command(&id, &text),
            AgentField::Args => self.set_agent_args(&id, &text),
            AgentField::Env => self.set_agent_env(&id, &text),
            AgentField::Prompt => self.set_agent_prompt(&id, &text),
        };
        if ok {
            self.fleet.agent_launch.editing = None;
            self.fleet.agent_launch.edit_field.set_text("");
        }
        ok
    }

    pub(super) fn save_agent_catalog(&mut self) -> bool {
        let mut file = AgentCatalogFile::default();
        for row in &self.fleet.agent_launch.clis {
            let prefs = row.prefs();
            if prefs != AgentPrefs::default() {
                file.agents.insert(row.id.to_owned(), prefs);
            }
        }
        let text = match serde_json::to_string_pretty(&file) {
            Ok(text) => text,
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.could_not_save_agent_settings_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
                return false;
            }
        };
        let dir = &self.fleet.agent_launch.data_dir;
        if let Err(err) = fs::create_dir_all(dir)
            .map_err(|err| err.to_string())
            .and_then(|()| {
                lumen_core::fsutil::write_atomic(&dir.join(AGENT_CATALOG_FILE), text)
                    .map_err(|err| err.to_string())
            })
        {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_save_agent_settings_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
            return false;
        }
        true
    }

    /// Save the program to run instead of the detected one (empty goes back to detection). The
    /// first word is the program; the rest are arguments that come before everything else.
    pub fn set_agent_command(&mut self, id: &str, command: &str) -> bool {
        let trimmed = command
            .trim()
            .chars()
            .take(MAX_FIELD_CHARS)
            .collect::<String>();
        if trimmed.contains('\0') || trimmed.contains('\n') {
            self.status = StatusMessage::error(lumen_i18n::tr(
                "state.msg.the_command_must_be_one_line_of_text",
            ));
            return false;
        }
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.command = trimmed;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.name_command_saved",
            &[(
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
            )],
        ));
        true
    }

    /// Save extra launch arguments for one agent.
    pub fn set_agent_args(&mut self, id: &str, args: &str) -> bool {
        let trimmed = args
            .trim()
            .chars()
            .take(MAX_FIELD_CHARS)
            .collect::<String>();
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.args = trimmed;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.name_arguments_arg0",
            &[
                (
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                ),
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                        &(if self.agent_cli(id).is_some_and(|row| row.args.is_empty()) {
                            "default".to_owned()
                        } else {
                            "saved".to_owned()
                        }),
                    )),
                ),
            ],
        ));
        true
    }

    /// Save environment lines (`KEY=VALUE` per line); malformed input is refused.
    pub fn set_agent_env(&mut self, id: &str, env: &str) -> bool {
        if let Err(err) = parse_env(env) {
            self.status = StatusMessage::error(err);
            return false;
        }
        let normalized = normalize_env(env)
            .chars()
            .take(MAX_FIELD_CHARS)
            .collect::<String>();
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.env = normalized;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.name_environment_saved",
            &[(
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
            )],
        ));
        true
    }

    /// Save the default prompt sent on launch.
    pub fn set_agent_prompt(&mut self, id: &str, prompt: &str) -> bool {
        let trimmed = prompt
            .trim()
            .chars()
            .take(MAX_FIELD_CHARS)
            .collect::<String>();
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.prompt = trimmed;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.name_default_prompt_arg0",
            &[
                (
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                ),
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                        &(if self.agent_cli(id).is_some_and(|row| row.prompt.is_empty()) {
                            "none".to_owned()
                        } else {
                            "saved".to_owned()
                        }),
                    )),
                ),
            ],
        ));
        true
    }

    /// Choose the model passed to launches of this agent (empty = the CLI's default).
    pub fn set_agent_model(&mut self, id: &str, model: &str) -> bool {
        let model = model
            .trim()
            .chars()
            .take(MAX_MODEL_CHARS)
            .collect::<String>();
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.model = model;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.name_model_saved",
            &[(
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
            )],
        ));
        true
    }

    /// Copy the install command of a missing agent.
    pub fn copy_agent_install_hint(&mut self, id: &str) {
        let Some(row) = self.agent_cli(id) else {
            return;
        };
        let hint = row.install_hint.to_owned();
        let name = row.name;
        let ok = self.clipboard_set(&hint);
        self.status = StatusMessage::from(if ok {
            lumen_i18n::tr_args(
                "state.msg.copied_name_install_command",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                )],
            )
        } else {
            crate::status::copy_failed().to_owned()
        });
    }

    /// Open the project page of an agent in the system browser.
    pub fn open_agent_homepage(&mut self, id: &str) {
        let Some(row) = self.agent_cli(id) else {
            return;
        };
        let url = row.homepage;
        if !crate::os::open_in_browser(url) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_open_url",
                &[("url", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&url)))],
            ));
        }
    }

    /// Route keys while the catalog overlay is open: editing fields, Escape to close, Tab between
    /// fields. Returns false when the overlay is closed.
    pub(crate) fn agent_catalog_key(&mut self, key: &KeyInput) -> bool {
        if !self.fleet.agent_launch.catalog_open {
            return false;
        }
        if let Some((id, field)) = self.fleet.agent_launch.editing.clone() {
            self.agent_edit_key(&id, field, key);
            return true;
        }
        if matches!(key, KeyInput::Escape) {
            self.close_agent_catalog();
        }
        true
    }

    pub(super) fn agent_edit_key(&mut self, id: &str, field: AgentField, key: &KeyInput) {
        match key {
            KeyInput::Enter => {
                if self.fleet.agent_launch.edit_field.preedit().is_empty() {
                    self.commit_agent_edit();
                }
            }
            KeyInput::Escape => self.cancel_agent_edit(),
            KeyInput::Tab | KeyInput::BackTab
                if self.fleet.agent_launch.edit_field.preedit().is_empty()
                    && self.commit_agent_edit() =>
            {
                let at = AgentField::ALL
                    .iter()
                    .position(|candidate| *candidate == field)
                    .unwrap_or(0);
                let count = AgentField::ALL.len();
                let next = if matches!(key, KeyInput::Tab) {
                    (at + 1) % count
                } else {
                    (at + count - 1) % count
                };
                self.begin_agent_edit(id, AgentField::ALL[next]);
            }
            _ => {
                edit_field_key(&mut self.fleet.agent_launch.edit_field, key);
            }
        }
    }

    /// Chords while the catalog overlay is open: paste into an edited field; everything else is
    /// swallowed so shortcuts do not act on the page behind the modal.
    pub(crate) fn agent_catalog_chord(&mut self, chord: Chord) -> bool {
        if !self.fleet.agent_launch.catalog_open {
            return false;
        }
        if self.fleet.agent_launch.editing.is_some() {
            let mods = chord.mods;
            match chord.key {
                ChordKey::Char('v') if mods.cmd => {
                    if let Some(text) = self.host.clipboard.text() {
                        let line: String = text
                            .lines()
                            .next()
                            .unwrap_or_default()
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect();
                        self.fleet.agent_launch.edit_field.insert(&line);
                    }
                    return true;
                }
                ChordKey::Backspace if mods.cmd => {
                    self.fleet.agent_launch.edit_field.set_text("");
                    return true;
                }
                ChordKey::Backspace if mods.alt => {
                    self.fleet.agent_launch.edit_field.delete_word_back();
                    return true;
                }
                ChordKey::Char('a') if mods.cmd => {
                    self.fleet.agent_launch.edit_field.select_all();
                    return true;
                }
                ChordKey::Char('c') if mods.cmd => {
                    if let Some(text) = self.fleet.agent_launch.edit_field.copy().map(str::to_owned)
                    {
                        self.clipboard_set(&text);
                    }
                    return true;
                }
                ChordKey::Char('x') if mods.cmd => {
                    if let Some(text) = self.fleet.agent_launch.edit_field.copy().map(str::to_owned)
                    {
                        self.clipboard_set(&text);
                        self.fleet.agent_launch.edit_field.cut();
                    }
                    return true;
                }
                ChordKey::Left | ChordKey::Right | ChordKey::Home | ChordKey::End => {
                    let shift = mods.shift;
                    let right = matches!(chord.key, ChordKey::Right | ChordKey::End);
                    let line = matches!(chord.key, ChordKey::Home | ChordKey::End);
                    match (mods.cmd, mods.alt, line, right) {
                        (true, _, _, true) => {
                            self.fleet.agent_launch.edit_field.move_line_end(shift)
                        }
                        (true, _, _, false) => {
                            self.fleet.agent_launch.edit_field.move_line_start(shift)
                        }
                        (_, true, _, true) => {
                            self.fleet.agent_launch.edit_field.move_word_right(shift)
                        }
                        (_, true, _, false) => {
                            self.fleet.agent_launch.edit_field.move_word_left(shift)
                        }
                        (_, _, _, true) => self.fleet.agent_launch.edit_field.move_right(shift),
                        (_, _, _, false) => self.fleet.agent_launch.edit_field.move_left(shift),
                    }
                    return true;
                }
                _ => {}
            }
        }
        true
    }

    /// Scenes about another part of the catalog list only the seeded agents.
    pub(crate) fn keep_installed_agent_clis(&mut self) {
        self.fleet
            .agent_launch
            .clis
            .retain(|cli| cli.status.installed());
    }
}
