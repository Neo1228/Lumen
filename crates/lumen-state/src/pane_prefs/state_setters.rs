//! State actions that change one pane preference.

use super::*;

impl State {
    #[must_use]
    pub fn pane_prefs(&self) -> &PanePrefs {
        &self.fleet.agent_launch.prefs
    }

    pub(super) fn save_pane_prefs(&mut self) {
        let dir = self.fleet.agent_launch.data_dir.clone();
        if let Err(err) = self.fleet.agent_launch.prefs.save(&dir) {
            self.status = crate::status::StatusMessage::error(err);
        }
    }

    pub(crate) fn edit_pane_prefs(&mut self, edit: impl FnOnce(&mut PanePrefs)) {
        edit(&mut self.fleet.agent_launch.prefs);
        lumen_provider::set_shared_processes(self.fleet.agent_launch.prefs.mcp_share_process);
        lumen_provider::set_deferred_mcp_tools(self.fleet.agent_launch.prefs.mcp_defer_tools);
        self.fleet.agent_launch.prefs.apply_http_proxy();
        let data_dir = self.fleet.agent_launch.data_dir.clone();
        self.fleet
            .agent_launch
            .prefs
            .sync_emulator_settings(&data_dir);
        self.fleet.agent_launch.prefs.apply_browser_runtime();
        self.save_pane_prefs();
    }

    /// The agent CLI new agents start as: the chosen default when installed and enabled, else the
    /// first installed enabled one.
    #[must_use]
    pub fn default_agent_id(&self) -> Option<&str> {
        let prefs = &self.fleet.agent_launch.prefs;
        let usable = |cli: &&crate::AgentCli| cli.status.installed() && prefs.agent_enabled(cli.id);
        self.agent_clis()
            .iter()
            .filter(usable)
            .find(|cli| cli.id == prefs.default_agent)
            .or_else(|| self.agent_clis().iter().find(usable))
            .map(|cli| cli.id)
    }

    pub fn set_default_agent(&mut self, id: &str) {
        let id = id.to_owned();
        self.edit_pane_prefs(|p| p.default_agent = id);
    }

    pub fn set_agent_permission_default(&mut self, mode: AgentPermission) {
        // Choosing for all agents clears the marked exceptions.
        self.edit_pane_prefs(|p| {
            p.permission = mode;
            p.permission_overrides.clear();
        });
    }

    /// Override one agent; the same mode as the default removes the override.
    pub fn set_agent_permission_override(&mut self, agent: &str, mode: AgentPermission) {
        let agent = agent.to_owned();
        self.edit_pane_prefs(|p| {
            if mode == p.permission {
                p.permission_overrides.remove(&agent);
            } else {
                p.permission_overrides.insert(agent, mode);
            }
        });
    }

    pub fn set_agent_enabled(&mut self, agent: &str, on: bool) {
        let agent = agent.to_owned();
        self.edit_pane_prefs(|p| {
            if on {
                p.disabled_agents.remove(&agent);
            } else {
                p.disabled_agents.insert(agent);
            }
        });
    }

    pub fn set_trust_folders(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.trust_folders = on);
    }

    pub fn set_resume_running_chats(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.resume_running_chats = on);
    }

    pub fn set_continue_after_limit(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.continue_after_limit = on);
    }

    pub fn set_auto_switch_account(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.auto_switch_account = on);
    }

    pub fn set_remove_fillers(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.remove_fillers = on);
    }

    pub fn set_final_newline(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.final_newline = on);
    }

    pub fn set_trim_trailing_whitespace(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.trim_trailing_whitespace = on);
    }

    /// Apply the save-time text rules to the open buffer as one undoable edit.
    pub(crate) fn tidy_editor_text_for_save(&mut self) {
        let prefs = &self.fleet.agent_launch.prefs;
        let (final_newline, trim) = (prefs.final_newline, prefs.trim_trailing_whitespace);
        let eol = self.app.settings_ui.prefs.editor_end_of_line;
        if !final_newline && !trim && eol == crate::settings::EditorEndOfLine::Auto {
            return;
        }
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let tidy = tidy_text(&editor.text, final_newline, trim);
        let tidy = convert_eol(&tidy, eol);
        if tidy != editor.text {
            self.edit_buffer(|field| field.replace_all(&tidy));
        }
    }

    pub fn set_pr_draft(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.pr_draft = on);
    }

    pub fn set_show_automations_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_automations_button = on);
    }

    pub fn set_show_tasks_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_tasks_button = on);
    }

    pub fn set_show_artifacts_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_artifacts_button = on);
    }

    pub fn set_show_skills_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_skills_button = on);
    }

    pub fn set_show_plugins_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_plugins_button = on);
    }

    pub fn set_show_mobile_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_mobile_button = on);
    }

    pub fn toggle_rail_auto_hide(&mut self) {
        let next = !self.pane_prefs().rail_auto_hide;
        self.edit_pane_prefs(|p| p.rail_auto_hide = next);
    }

    pub fn set_show_titlebar_app_name(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_titlebar_app_name = on);
    }

    pub fn set_status_usage_remaining(&mut self, on: bool) {
        self.set_pref(|p| p.status_usage_remaining = on);
    }

    pub fn set_status_show_usage(&mut self, on: bool) {
        self.set_pref(|p| p.status_show_usage = on);
    }

    pub fn set_status_show_resources(&mut self, on: bool) {
        self.set_pref(|p| p.status_show_resources = on);
    }

    /// Settings › Terminal › Floating terminal: turn the whole feature on or off. Turning it off
    /// minimizes an open panel (its shell keeps running).
    pub fn set_floating_terminal_enabled(&mut self, on: bool) {
        self.set_pref(|p| p.floating_terminal_enabled = on);
        if !on {
            self.close_floating_terminal();
        }
    }

    pub fn set_floating_terminal_status_button(&mut self, on: bool) {
        self.set_pref(|p| p.floating_terminal_status_button = on);
    }

    pub fn set_status_bar_visible(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.status_bar_visible = on);
    }

    /// Choose a template by its index in [`BRANCH_TEMPLATES`].
    pub fn set_branch_template_choice(&mut self, index: usize) {
        if let Some(template) = BRANCH_TEMPLATES.get(index) {
            self.set_branch_template(template);
        }
    }

    /// Choose how new worktree branches are named; one of [`BRANCH_TEMPLATES`] or empty.
    pub fn set_branch_template(&mut self, template: &str) {
        if !valid_branch_template(template) {
            self.status = crate::status::StatusMessage::error(lumen_i18n::tr(
                "state.msg.not_a_valid_branch_template",
            ));
            return;
        }
        let value = template.trim().to_owned();
        self.edit_pane_prefs(|p| p.branch_template = value);
    }

    /// With "resume running chats" on, send the prompt again of the active chat's turn that the
    /// last quit cut off. Other chats keep the interrupted note and `/retry`.
    pub(crate) fn resume_interrupted_active_turn(&mut self) {
        if self.host.headless || !self.fleet.agent_launch.prefs.resume_running_chats {
            return;
        }
        let cut_off = self
            .active_session()
            .and_then(|session| session.messages.last())
            .is_some_and(|msg| msg.error && msg.text.ends_with(crate::chat::INTERRUPTED_NOTE));
        // Without a usable model the turn would only add a second error: keep the note.
        let ready = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
            .is_some_and(|spec| spec.available);
        if cut_off && ready {
            self.retry_last_turn();
        }
    }
}

/// `text` with trailing blanks stripped from every line and a final line break added.
#[must_use]
pub(crate) fn tidy_text(text: &str, final_newline: bool, trim: bool) -> String {
    let mut out = if trim {
        let mut joined = String::with_capacity(text.len());
        let mut lines = text.split('\n').peekable();
        while let Some(line) = lines.next() {
            let body = line.strip_suffix('\r');
            let kept = body.unwrap_or(line).trim_end_matches([' ', '\t']);
            joined.push_str(kept);
            if body.is_some() {
                joined.push('\r');
            }
            if lines.peek().is_some() {
                joined.push('\n');
            }
        }
        joined
    } else {
        text.to_owned()
    };
    if final_newline && !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Rewrite line endings for an explicit `LF` or `CRLF` choice; `Auto` keeps the text.
#[must_use]
pub(crate) fn convert_eol(text: &str, mode: crate::settings::EditorEndOfLine) -> String {
    match mode {
        crate::settings::EditorEndOfLine::Auto => text.to_owned(),
        crate::settings::EditorEndOfLine::Lf => text.replace("\r\n", "\n"),
        crate::settings::EditorEndOfLine::Crlf => text.replace("\r\n", "\n").replace('\n', "\r\n"),
    }
}

/// `YYYYMMDD` (UTC) of a Unix time in seconds, for branch name templates.
#[must_use]
pub(crate) fn ymd(unix: u64) -> String {
    let days = (unix / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}")
}

// --- Settings panes A setters -------------------------------------------------------------
impl State {
    pub(super) fn set_pref<F: FnOnce(&mut PanePrefs)>(&mut self, edit: F) {
        self.edit_pane_prefs(edit);
    }

    pub fn set_terminal_shell_mode(&mut self, custom: bool) {
        self.set_pref(|p| {
            p.terminal_shell_mode = if custom { "custom" } else { "system" }.to_owned()
        });
    }

    pub fn set_terminal_contrast(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_contrast = index.min(2));
    }

    pub fn set_terminal_bold_bright(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_bold_bright = on);
    }

    pub fn set_terminal_inline_images(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_inline_images = on);
    }

    pub fn set_terminal_image_previews(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_image_previews = on);
    }

    pub fn step_terminal_scroll_speed(&mut self, which: u8, up: bool) {
        self.set_pref(|p| {
            let field = match which {
                0 => &mut p.terminal_scroll_normal_x100,
                _ => &mut p.terminal_scroll_tui_x100,
            };
            let (min, max, step) = match which {
                0 => (50, 300, 5),
                _ => (100, 1000, 100),
            };
            *field = if up {
                (*field + step).min(max)
            } else {
                (*field).saturating_sub(step).max(min)
            };
        });
    }

    pub fn set_terminal_scroll_speed(&mut self, which: u8, x100: u16) {
        self.set_pref(|p| {
            let (min, max) = if which == 0 { (50, 300) } else { (100, 1000) };
            let field = match which {
                0 => &mut p.terminal_scroll_normal_x100,
                _ => &mut p.terminal_scroll_tui_x100,
            };
            *field = x100.clamp(min, max);
        });
    }

    pub fn reset_terminal_scroll_speed(&mut self) {
        self.set_pref(|p| {
            p.terminal_scroll_normal_x100 = 115;
            p.terminal_scroll_tui_x100 = 100;
        });
    }

    pub fn set_appearance_reduce_effects(&mut self, on: bool) {
        self.set_pref(|p| p.appearance_reduce_effects = on);
    }

    /// Save the proxy URL; `false` (with an error in the status line) when it is not a valid
    /// http, https or socks proxy URL.
    pub fn set_http_proxy_url(&mut self, value: &str) -> bool {
        if lumen_common::net_proxy::validate_url(value).is_err() {
            self.status =
                crate::status::StatusMessage::error(lumen_i18n::tr("settings_b.proxy.url_invalid"));
            return false;
        }
        self.set_pref(|p| p.http_proxy_url = value.trim().to_owned());
        true
    }

    pub fn set_http_proxy_bypass(&mut self, value: &str) {
        self.set_pref(|p| p.http_proxy_bypass = value.trim().to_owned());
    }

    pub fn set_mcp_defer_tools(&mut self, on: bool) {
        self.set_pref(|p| p.mcp_defer_tools = on);
    }

    pub fn set_mcp_share_process(&mut self, on: bool) {
        self.set_pref(|p| p.mcp_share_process = on);
    }

    pub fn set_terminal_scroll_on_input(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_scroll_on_input = on);
    }

    pub fn set_terminal_right_click_paste(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_right_click_paste = on);
    }

    pub fn set_terminal_focus_follows_mouse(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_focus_follows_mouse = on);
    }

    pub fn set_terminal_trim_indent_copy(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_trim_indent_copy = on);
    }

    pub fn set_terminal_allow_osc52(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_allow_osc52 = on);
    }

    pub fn set_terminal_predict_remote(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_predict_remote = index.min(2));
        self.apply_terminal_preferences();
    }

    pub fn set_terminal_predicted_style(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_predicted_style = index.min(2));
        self.apply_terminal_preferences();
    }

    pub fn set_terminal_save_history(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_save_history = on);
    }

    pub fn set_terminal_option_as_alt(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_option_as_alt = index.min(3));
    }

    pub fn set_terminal_jis_yen(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_jis_yen = on);
    }

    pub fn set_browser_agent_use(&mut self, on: bool) {
        self.set_pref(|p| p.browser_agent_use = on);
        self.sync_agent_tools();
    }

    pub fn set_computer_use(&mut self, on: bool) {
        self.set_pref(|p| p.computer_use = on);
        self.sync_agent_tools();
    }

    pub fn set_computer_ask_each_action(&mut self, on: bool) {
        self.set_pref(|p| p.computer_ask_each_action = on);
        self.sync_agent_tools();
    }

    /// Write the agent tool switches where the native provider tools read them.
    pub fn sync_agent_tools(&mut self) {
        let prefs = self.pane_prefs().clone();
        let settings = lumen_computer::ToolSettings {
            browser_use: prefs.browser_agent_use,
            computer_use: prefs.computer_use,
            computer_ask_each_action: prefs.computer_ask_each_action,
            computer_kill_chord: prefs.computer_kill_chord.clone(),
        };
        let dir = self.fleet.agent_launch.data_dir.clone();
        if let Err(err) = settings.save(&dir) {
            self.status = crate::status::StatusMessage::error(err);
        }
    }

    /// Engage the computer-use kill switch (sentinel file checked before every action).
    pub fn engage_computer_kill_switch(&mut self) {
        let dir = self.fleet.agent_launch.data_dir.clone();
        match lumen_computer::engage_kill_switch(&dir) {
            Ok(()) => {
                self.status = crate::status::StatusMessage::info(lumen_i18n::tr(
                    "state.msg.computer_use_stopped",
                ));
            }
            Err(err) => self.status = crate::status::StatusMessage::error(err),
        }
    }

    /// Release the computer-use kill switch.
    pub fn release_computer_kill_switch(&mut self) {
        let dir = self.fleet.agent_launch.data_dir.clone();
        match lumen_computer::release_kill_switch(&dir) {
            Ok(()) => {
                self.status = crate::status::StatusMessage::info(lumen_i18n::tr(
                    "state.msg.computer_use_released",
                ));
            }
            Err(err) => self.status = crate::status::StatusMessage::error(err),
        }
    }

    /// Whether the computer-use kill switch is engaged.
    pub fn computer_kill_switch_engaged(&self) -> bool {
        lumen_computer::kill_switch_engaged(&self.fleet.agent_launch.data_dir)
    }

    /// Helper programs present on PATH for the current OS.
    pub fn computer_helper_status(&self) -> Vec<(&'static str, bool)> {
        let os = lumen_computer::TargetOs::current();
        let computer = lumen_computer::Computer::new(os);
        let names: &[&'static str] = match os {
            lumen_computer::TargetOs::MacOs => {
                &["screencapture", "osascript", "sips", "lsappinfo", "open"]
            }
            lumen_computer::TargetOs::Linux => &[],
            lumen_computer::TargetOs::Windows => &["powershell", "pwsh"],
        };
        names
            .iter()
            .map(|name| (*name, computer.which(name).is_some()))
            .collect()
    }

    /// Open one permission onboarding pane in System Settings (macOS deep link).
    pub fn open_computer_permission_settings(&mut self, step_id: &str) {
        let computer = lumen_computer::Computer::new(lumen_computer::TargetOs::current());
        match computer.open_permission_settings(step_id) {
            Ok(()) => {
                self.status = crate::status::StatusMessage::info(lumen_i18n::tr(
                    "state.msg.opened_permission_settings",
                ));
            }
            Err(err) => self.status = crate::status::StatusMessage::error(err),
        }
    }

    /// Kill-switch hotkey: engages the sentinel when computer use is on and the chord matches.
    pub fn computer_kill_switch_chord(&mut self, chord: lumen_input::Chord) -> bool {
        if !self.pane_prefs().computer_use {
            return false;
        }
        let configured = self.pane_prefs().computer_kill_chord.clone();
        let pressed = chord_to_text(chord);
        let Ok(pressed_chord) = lumen_computer::KeyChord::parse(&pressed) else {
            return false;
        };
        let Ok(wanted) = lumen_computer::KeyChord::parse(&configured) else {
            return false;
        };
        if pressed_chord.canonical() != wanted.canonical() {
            return false;
        }
        self.engage_computer_kill_switch();
        true
    }

    pub fn set_browser_zoom(&mut self, index: u8) {
        self.set_pref(|p| p.browser_zoom = index.min(6));
        self.browser_apply_default_zoom();
    }

    pub fn set_browser_memory_saver(&mut self, on: bool) {
        self.set_pref(|p| p.browser_memory_saver = on);
    }

    pub fn set_browser_memory_minutes(&mut self, index: u8) {
        self.set_pref(|p| p.browser_memory_minutes = index.min(3));
    }

    pub fn set_browser_user_agent(&mut self, index: u8) {
        self.set_pref(|p| p.browser_user_agent = index.min(2));
        self.browser_apply_identity();
    }

    pub fn set_browser_link_routing(&mut self, index: u8) {
        self.set_pref(|p| p.browser_link_routing = index.min(2));
    }

    pub fn set_browser_modifier_shift(&mut self, on: bool) {
        self.set_pref(|p| p.browser_modifier_shift = on);
    }

    pub fn set_browser_open_background(&mut self, on: bool) {
        self.set_pref(|p| p.browser_open_background = on);
    }

    pub fn set_browser_open_placement(&mut self, index: u8) {
        self.set_pref(|p| p.browser_open_placement = index.min(2));
    }

    pub fn set_browser_plain_click(&mut self, index: u8) {
        self.set_pref(|p| p.browser_plain_click = index.min(2));
    }

    pub fn set_browser_middle_click(&mut self, index: u8) {
        self.set_pref(|p| p.browser_middle_click = index.min(2));
    }

    pub fn set_browser_localhost_labels(&mut self, on: bool) {
        self.set_pref(|p| p.browser_localhost_labels = on);
    }

    pub fn set_browser_profile_new_tabs(&mut self, index: u8) {
        self.set_pref(|p| p.browser_profile_new_tabs = index.min(1));
    }

    pub fn browser_dialog_open(&mut self, kind: &str) {
        self.set_pref(|p| {
            p.browser_dialog = kind.to_owned();
            p.browser_dialog_error.clear();
        });
        let field = match kind {
            "cookies" => Some(crate::SettingsField::BrowserCookieFile),
            _ => None,
        };
        if let Some(field) = field {
            self.settings_focus_field(field);
        }
    }

    pub fn browser_dialog_close(&mut self) {
        self.set_pref(|p| {
            p.browser_dialog.clear();
            p.browser_dialog_error.clear();
        });
        self.settings_blur();
    }

    pub fn set_browser_remote_workspaces(&mut self, index: u8) {
        self.set_pref(|p| p.browser_remote_workspaces = index.min(1));
    }

    pub fn set_browser_ssh_workspaces(&mut self, index: u8) {
        self.set_pref(|p| p.browser_ssh_workspaces = index.min(1));
    }

    pub fn set_mobile_machine_name(&mut self, name: String) {
        self.set_pref(|p| p.mobile_machine_name = name);
    }

    pub fn set_mobile_emulator_enabled(&mut self, on: bool) {
        self.set_pref(|p| p.mobile_emulator_enabled = on);
        if on {
            self.emulator_refresh();
        }
    }

    pub fn set_mobile_emulator_open(&mut self, index: u8) {
        self.set_pref(|p| p.mobile_emulator_open = index.min(2));
    }

    pub fn set_mobile_emulator_default_device(&mut self, device: &str) {
        self.set_pref(|p| p.mobile_emulator_device = device.trim().to_owned());
    }

    pub fn set_share_allow_publish(&mut self, on: bool) {
        self.set_pref(|p| p.share_allow_publish = on);
    }

    pub fn set_share_destination(&mut self, index: u8) {
        self.set_pref(|p| p.share_destination = index.min(3));
    }

    pub fn set_share_publish_links(&mut self, on: bool) {
        self.set_pref(|p| p.share_publish_links = on);
    }

    pub fn set_app_font_family(&mut self, slot: &'static str) {
        self.set_pref(|p| p.app_font_family = slot.to_owned());
    }

    pub fn set_theme_light_slot_index(&mut self, index: u8) {
        self.adopt_theme_slots();
        let id = self.theme_slot_id(false, index);
        self.set_pref(|p| p.theme_light_slot = id);
    }

    pub fn set_theme_dark_slot_index(&mut self, index: u8) {
        self.adopt_theme_slots();
        let id = self.theme_slot_id(true, index);
        self.set_pref(|p| p.theme_dark_slot = id);
    }

    pub fn set_app_font_family_index(&mut self, index: u8) {
        self.set_app_font_family(if index == 0 { "geist" } else { "system" });
    }

    pub fn set_usage_analytics(&mut self, on: bool) {
        self.set_pref(|p| p.usage_analytics = on);
    }

    pub fn reload_plugins(&mut self) {
        self.refresh_runtime_extensions_async();
        self.settings_show_note("Plugins rescanned");
    }

    pub fn set_plugin_filter(&mut self, filter: &str) {
        self.set_pref(|p| p.plugin_filter = filter.to_owned());
    }

    pub fn set_plugin_sort(&mut self, index: u8) {
        self.set_pref(|p| {
            p.plugin_sort = if index == 0 { "popular" } else { "name" }.to_owned();
        });
    }

    pub fn set_task_provider_shown(&mut self, provider: &str, on: bool) {
        self.set_pref(|p| match provider {
            "github" => p.task_show_github = on,
            "gitlab" => p.task_show_gitlab = on,
            "linear" => p.task_show_linear = on,
            "jira" => p.task_show_jira = on,
            _ => {}
        });
    }
}
