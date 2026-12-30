//! State actions of the settings window and its keys.

use super::*;

impl State {
    pub fn settings_ui(&self) -> &SettingsUi {
        &self.app.settings_ui
    }

    /// Open Settings on `pane`.
    pub fn show_settings_pane(&mut self, pane: SettingsPane) {
        self.show_settings();
        self.settings_select_pane(pane);
    }

    /// Open Settings on `pane` and scroll to the row `anchor`.
    pub fn show_settings_anchor(&mut self, pane: SettingsPane, anchor: &'static str) {
        self.show_settings_pane(pane);
        self.app.settings_ui.pending_anchor = Some(anchor);
        self.app.settings_ui.highlight = Some((anchor, self.store.clock.now()));
        self.app.settings_ui.highlight_serial =
            self.app.settings_ui.highlight_serial.wrapping_add(1);
    }

    pub fn settings_select_pane(&mut self, pane: SettingsPane) {
        if pane == SettingsPane::Plugins && !self.host.headless {
            self.plugin_catalog_ensure_loaded();
        }
        let ui = &mut self.app.settings_ui;
        ui.pane = pane;
        ui.sub = None;
        ui.general_pages.editing_app = None;
        ui.custom_draft = None;
        if let Some(query) = ui.field_mut(SettingsField::Search) {
            query.set_text("");
        }
        ui.result_index = 0;
        ui.nav_open = false;
        ui.focus = None;
        ui.pending_anchor = None;
        ui.highlight = None;
        ui.confirm = None;
        ui.mcp.form = None;
        ui.open_select = None;
        self.layout.settings_scroll = 0.0;
        self.frame.settings_glide = None;
        self.enter_settings_pane(pane);
    }

    /// Back button: leave Settings for the app.
    pub fn settings_back(&mut self) {
        self.app.settings_ui.focus = None;
        self.close_settings();
    }

    /// The pointer is over the sidebar list (the wheel scrolls it, not the page).
    pub(crate) fn settings_nav_hovered(&self) -> bool {
        self.frame.hovered.as_deref().is_some_and(|key| {
            key.contains("settings.nav.")
                || key.contains("settings.result.")
                || key.contains("settings.sidebar")
        }) && !self
            .frame
            .hovered
            .as_deref()
            .is_some_and(|key| key.contains("settings.nav.toggle"))
    }

    /// Wheel over the sidebar list: scroll it. `delta` is positive towards the top.
    pub(crate) fn scroll_settings_nav(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        let (content, view) = self.app.settings_ui.nav_extent.get();
        let max = (content - view).max(0.0);
        self.app.settings_ui.nav_scroll = (self.app.settings_ui.nav_scroll - delta).clamp(0.0, max);
    }

    /// Whether the Appearance pane's Advanced disclosure is expanded.
    #[must_use]
    pub fn appearance_advanced(&self) -> bool {
        self.app.settings_ui.appearance_advanced
    }

    /// Expand or collapse the Appearance pane's Advanced disclosure.
    pub fn toggle_appearance_advanced(&mut self) {
        self.app.settings_ui.appearance_advanced = !self.app.settings_ui.appearance_advanced;
    }

    /// Whether the collapsed section `id` of a settings pane is expanded.
    #[must_use]
    pub fn settings_disclosed(&self, id: &str) -> bool {
        self.app.settings_ui.disclosed.contains(id)
    }

    /// Expand the settings section `id`.
    pub fn settings_disclose(&mut self, id: &'static str) {
        self.app.settings_ui.disclosed.insert(id);
    }

    /// Expand or collapse the settings section `id`.
    pub fn settings_toggle_disclosure(&mut self, id: &'static str) {
        if !self.app.settings_ui.disclosed.remove(id) {
            self.app.settings_ui.disclosed.insert(id);
        }
    }

    pub fn settings_toggle_nav(&mut self) {
        self.app.settings_ui.nav_open = !self.app.settings_ui.nav_open;
    }

    /// Expand or collapse a row dropdown in Settings.
    pub fn settings_toggle_select(&mut self, id: &'static str) {
        self.app.settings_ui.toggle_select(id);
    }

    /// Collapse whichever row dropdown is expanded.
    pub fn settings_close_select(&mut self) {
        self.app.settings_ui.close_select();
    }

    pub fn settings_set_query(&mut self, query: &str) {
        if let Some(field) = self.app.settings_ui.field_mut(SettingsField::Search) {
            field.set_text(query);
        }
        self.app.settings_ui.result_index = 0;
        self.app.settings_ui.nav_scroll = 0.0;
    }

    pub fn settings_clear_query(&mut self) {
        self.settings_set_query("");
    }

    pub fn settings_activate_result(&mut self, index: usize) {
        let hits = self.app.settings_ui.results();
        let Some(hit) = hits.get(index) else {
            return;
        };
        let (pane, anchor) = (hit.entry.pane, hit.entry.anchor);
        self.settings_select_pane(pane);
        if pane == SettingsPane::General
            && let Some(sub) = super::super::SettingsSub::owning(anchor)
        {
            self.settings_open_sub(sub);
        }
        self.app.settings_ui.pending_anchor = Some(anchor);
        self.app.settings_ui.highlight = Some((anchor, self.store.clock.now()));
        self.app.settings_ui.highlight_serial =
            self.app.settings_ui.highlight_serial.wrapping_add(1);
        if anchor == "mcp-add" {
            self.mcp_form_open(None);
        }
        if anchor == "accounts-form" {
            self.settings_disclose("account-form");
        }
    }

    pub fn settings_toggle_keys(&mut self) {
        self.app.settings_ui.reveal_keys = !self.app.settings_ui.reveal_keys;
    }

    /// Scroll the open pane to the row anchored as `anchor` and light it up.
    pub(crate) fn settings_reveal(&mut self, anchor: &'static str) {
        self.app.settings_ui.pending_anchor = Some(anchor);
        self.app.settings_ui.highlight = Some((anchor, self.store.clock.now()));
        self.app.settings_ui.highlight_serial =
            self.app.settings_ui.highlight_serial.wrapping_add(1);
    }

    pub fn settings_focus_field(&mut self, field: SettingsField) {
        self.app.settings_ui.focus = Some(field);
        if let Some(inner) = self.app.settings_ui.field_mut(field) {
            inner.set_preedit("");
        }
    }

    /// Whatever Settings owned lets go when the route leaves it.
    pub(crate) fn settings_leave(&mut self) {
        self.settings_blur();
        self.app.settings_ui.open_select = None;
        self.app.settings_ui.nav_open = false;
        self.app.settings_ui.confirm = None;
    }

    pub fn settings_blur(&mut self) {
        let was = self.app.settings_ui.focus.take();
        if was == Some(SettingsField::WorkspaceDir) {
            self.commit_workspace_dir();
        }
        if was == Some(SettingsField::TerminalScrollback) {
            self.commit_terminal_scrollback_field();
        }
        if was == Some(SettingsField::NotifyCustomFile) {
            let path = self
                .app
                .settings_ui
                .text(SettingsField::NotifyCustomFile)
                .to_owned();
            self.set_notification_custom_file(&path);
        }
        if was == Some(SettingsField::OrchestrationDepth) {
            let text = self
                .app
                .settings_ui
                .text(SettingsField::OrchestrationDepth)
                .to_owned();
            self.orchestration_commit_depth_text(&text);
        }
    }

    /// Open a General sub-page (its breadcrumb and back button replace the pane title).
    pub fn settings_open_sub(&mut self, sub: super::super::SettingsSub) {
        let ui = &mut self.app.settings_ui;
        ui.pane = SettingsPane::General;
        ui.sub = Some(sub);
        ui.focus = None;
        ui.pending_anchor = None;
        ui.highlight = None;
        ui.confirm = None;
        ui.open_select = None;
        self.layout.settings_scroll = 0.0;
        self.enter_general_sub(sub);
    }

    /// Leave the open sub-page for the General pane.
    pub fn settings_close_sub(&mut self) {
        if self.app.settings_ui.sub.is_none() {
            return;
        }
        self.app.settings_ui.sub = None;
        self.app.settings_ui.focus = None;
        self.app.settings_ui.general_pages.editing_app = None;
        self.app.settings_ui.custom_draft = None;
        self.layout.settings_scroll = 0.0;
    }

    /// The editing state of a settings text field.
    pub(crate) fn settings_field(&self, field: SettingsField) -> Option<&TextField> {
        self.app.settings_ui.field(field)
    }

    pub(crate) fn settings_field_mut(&mut self, field: SettingsField) -> Option<&mut TextField> {
        self.app.settings_ui.field_mut(field)
    }

    /// Replace the text of `field` (tests and the MCP form prefill).
    pub(crate) fn settings_set_text(&mut self, field: SettingsField, text: &str) {
        if field == SettingsField::Search {
            self.settings_set_query(text);
        } else if let Some(inner) = self.app.settings_ui.field_mut(field) {
            inner.set_text(text);
            inner.move_doc_end(false);
        }
    }

    /// First press arms `action`, the second (within the window) performs it. True when it
    /// should run now.
    pub fn settings_confirm(&mut self, action: Confirm) -> bool {
        let now = self.store.clock.now();
        if self.app.settings_ui.confirm_armed(&action)
            && self
                .app
                .settings_ui
                .confirm
                .as_ref()
                .is_some_and(|(_, since)| now.saturating_duration_since(*since) < CONFIRM_WINDOW)
        {
            self.app.settings_ui.confirm = None;
            return true;
        }
        self.app.settings_ui.confirm = Some((action, now));
        false
    }

    pub fn settings_cancel_confirm(&mut self) {
        self.app.settings_ui.confirm = None;
    }

    /// Keyboard focus moved to `key` (`None`: nowhere). A text field that no longer holds focus
    /// stops taking text.
    pub(crate) fn settings_focus_key_changed(&mut self, key: Option<&str>) {
        let landed = key.and_then(|key| {
            SettingsField::ALL.into_iter().find(|field| {
                let wanted = format!("settings.field.{}", field.slug());
                key == wanted || key.ends_with(&format!(".{wanted}"))
            })
        });
        if let Some(field) = landed {
            if self.app.settings_ui.focus != Some(field) {
                self.settings_focus_field(field);
            }
            return;
        }
        if self.app.settings_ui.focus.is_some() {
            self.settings_blur();
        }
    }

    /// Settings is the route.
    pub fn settings_fullscreen(&self) -> bool {
        self.page() == Some(crate::PageKind::Settings)
    }

    /// A settings text field owns the keyboard.
    pub(crate) fn settings_field_active(&self) -> bool {
        self.app.settings_ui.focus.is_some()
            && (self.settings_fullscreen() || self.automation.bots.templates.open)
    }

    pub(super) fn edit_settings_field(&mut self, edit: impl FnOnce(&mut TextField)) -> bool {
        let Some(field) = self.app.settings_ui.focus else {
            return false;
        };
        let Some(inner) = self.app.settings_ui.field_mut(field) else {
            return false;
        };
        let before = inner.revision();
        edit(inner);
        let changed = inner.revision() != before;
        if changed && field == SettingsField::Search {
            self.app.settings_ui.result_index = 0;
            self.app.settings_ui.nav_scroll = 0.0;
        }
        changed
    }

    /// Keys while a settings field has focus. True when the key was consumed (all editing and
    /// caret keys are: they must not reach the composer).
    pub(crate) fn settings_field_key(&mut self, key: &KeyInput) -> bool {
        let Some(field) = self.app.settings_ui.focus else {
            return false;
        };
        if !self.settings_field_active() {
            return false;
        }
        match key {
            KeyInput::Enter => {
                if self
                    .app
                    .settings_ui
                    .field(field)
                    .is_some_and(|inner| !inner.preedit().is_empty())
                {
                    return true;
                }
                self.settings_field_enter(field);
            }
            KeyInput::Escape => return self.settings_field_escape(field),
            KeyInput::Up | KeyInput::Down if field == SettingsField::Search => {
                let count = self.app.settings_ui.results().len();
                if count > 0 {
                    let step = if matches!(key, KeyInput::Up) {
                        count - 1
                    } else {
                        1
                    };
                    self.app.settings_ui.result_index =
                        (self.app.settings_ui.result_index + step) % count;
                }
            }
            KeyInput::Tab | KeyInput::BackTab => {
                let group = if SettingsField::MCP_FORM.contains(&field) {
                    SettingsField::MCP_FORM.as_slice()
                } else if SettingsField::ACCOUNT_FORM.contains(&field) {
                    SettingsField::ACCOUNT_FORM.as_slice()
                } else if SettingsField::REPO_FORM.contains(&field) {
                    SettingsField::REPO_FORM.as_slice()
                } else if SettingsField::QUICK_FORM.contains(&field) {
                    SettingsField::QUICK_FORM.as_slice()
                } else if SettingsField::REMOTE_FORM.contains(&field) {
                    SettingsField::REMOTE_FORM.as_slice()
                } else if SettingsField::DICTATION_FORM.contains(&field) {
                    SettingsField::DICTATION_FORM.as_slice()
                } else if SettingsField::INTEGRATION_FORM.contains(&field) {
                    SettingsField::INTEGRATION_FORM.as_slice()
                } else {
                    &[]
                };
                if let Some(at) = group.iter().position(|f| *f == field)
                    && !group.is_empty()
                {
                    let count = group.len();
                    let next = if matches!(key, KeyInput::Tab) {
                        (at + 1) % count
                    } else {
                        (at + count - 1) % count
                    };
                    self.settings_focus_field(group[next]);
                }
            }
            _ => {
                self.edit_settings_field(|inner| {
                    edit_field_key(inner, key);
                });
            }
        }
        true
    }

    pub(super) fn settings_save_endpoint(&mut self, field: SettingsField) {
        let endpoint = self.app.settings_ui.text(field).to_owned();
        if field == SettingsField::TelemetryEndpoint {
            self.set_telemetry_endpoint(&endpoint);
        } else {
            self.set_crash_endpoint(&endpoint);
        }
        self.settings_blur();
    }

    pub(super) fn is_bot_field(field: SettingsField) -> bool {
        matches!(
            field,
            SettingsField::BotName
                | SettingsField::BotInstructions
                | SettingsField::BotMemoryAdd
                | SettingsField::BotTokenA
                | SettingsField::BotTokenB
                | SettingsField::BotTokenC
                | SettingsField::BotAvatarPath
                | SettingsField::BotChats
                | SettingsField::BotUsers
                | SettingsField::BotScopePath
                | SettingsField::BotCron
                | SettingsField::BotPrompt
                | SettingsField::BotTemplateSearch
                | SettingsField::BotItemAdd
                | SettingsField::BotItemTitle
                | SettingsField::BotItemDetail
                | SettingsField::BotItemComment
                | SettingsField::BotItemLink
                | SettingsField::BotItemDue
                | SettingsField::BotLookSchedule
                | SettingsField::BotLookPrompt
                | SettingsField::BotRoomName
                | SettingsField::BotRoomChat
                | SettingsField::BotTools
                | SettingsField::BotMcpServers
                | SettingsField::BotPrRepos
                | SettingsField::BotPrToken
                | SettingsField::BotWebhookSecret
        )
    }

    #[allow(clippy::too_many_lines, reason = "one dispatch arm per SettingsField")]
    pub(super) fn settings_field_enter(&mut self, field: SettingsField) {
        if Self::is_bot_field(field) {
            self.bots_field_enter(field);
            return;
        }
        match field {
            SettingsField::Search => {
                let index = self.app.settings_ui.result_index;
                self.settings_activate_result(index);
            }
            SettingsField::TerminalShell => {
                let shell = self.app.settings_ui.text(field).to_owned();
                self.set_terminal_shell(&shell);
                self.settings_blur();
            }
            SettingsField::TerminalScrollback => {
                self.commit_terminal_scrollback_field();
                self.settings_blur();
            }
            SettingsField::NotifyCustomFile => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.set_notification_custom_file(&path);
                self.settings_blur();
            }
            SettingsField::HttpProxyUrl => {
                let url = self.app.settings_ui.text(field).to_owned();
                self.set_http_proxy_url(&url);
                self.settings_blur();
            }
            SettingsField::HttpProxyBypass => {
                let rules = self.app.settings_ui.text(field).to_owned();
                self.set_http_proxy_bypass(&rules);
                self.settings_blur();
            }
            SettingsField::ColorSchemePath => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.import_color_scheme(&path);
                self.settings_blur();
            }
            SettingsField::ProfileImportPath => {
                self.preview_settings_import();
                self.settings_blur();
            }
            SettingsField::McpName
            | SettingsField::McpTarget
            | SettingsField::McpArgs
            | SettingsField::McpExtra => self.mcp_form_submit(),
            SettingsField::AccountName
            | SettingsField::AccountBaseUrl
            | SettingsField::AccountKeys
            | SettingsField::AccountModel
            | SettingsField::AccountModels => self.accounts_save_form(),
            SettingsField::RepoBase
            | SettingsField::RepoPrefix
            | SettingsField::RepoScript
            | SettingsField::RepoTimeout
            | SettingsField::RepoGlobs
            | SettingsField::RepoRun => self.settings_repo_save(),
            // Enter keeps a variable on this computer; sharing it is its own button.
            SettingsField::RepoEnv => self.settings_repo_env_add(false),
            SettingsField::QuickLabel | SettingsField::QuickCommand => self.settings_quick_add(),
            SettingsField::IntegrationUrl
            | SettingsField::IntegrationUser
            | SettingsField::IntegrationToken
            | SettingsField::IntegrationWorkspace
            | SettingsField::IntegrationProject
            | SettingsField::IntegrationClientId => self.integrations_submit_field(),
            SettingsField::BrowserHome => {
                self.settings_save_browser_home();
                self.settings_blur();
            }
            SettingsField::BrowserUserAgent => {
                self.settings_save_browser_custom_user_agent();
                self.settings_blur();
            }
            SettingsField::BrowserCookieFile => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.browser_import_cookies(&path);
                self.settings_blur();
            }
            SettingsField::MobileMachineName => {
                let name = self.app.settings_ui.text(field).trim().to_owned();
                self.set_mobile_machine_name(name);
                self.settings_blur();
            }
            SettingsField::PluginSearch => self.settings_blur(),
            SettingsField::PluginSource => {
                self.install_plugin_from_field();
                self.settings_blur();
            }
            SettingsField::PluginValue => self.plugin_commit_edit(),
            SettingsField::GitBranchPrefix => {
                self.settings_save_branch_prefix();
                self.settings_blur();
            }
            SettingsField::GitCommitHint => {
                self.settings_save_commit_hint();
                self.settings_blur();
            }
            SettingsField::GitCommitPrompt => {
                self.settings_save_commit_prompt();
                self.settings_blur();
            }
            SettingsField::GitDefaultBase => {
                self.settings_save_default_base();
                self.settings_blur();
            }
            SettingsField::RemoteLabel
            | SettingsField::RemoteHost
            | SettingsField::RemotePort
            | SettingsField::RemoteIdentity
            | SettingsField::RemoteJump => self.settings_remote_add(),
            SettingsField::WorkspaceDir => {
                self.commit_workspace_dir();
                self.settings_blur();
            }
            SettingsField::WorktreeRoot => self.add_worktree_source_from_field(),
            SettingsField::OpenInLabel | SettingsField::OpenInCommand => self.finish_open_in_edit(),
            SettingsField::ShortcutSearch => self.settings_blur(),
            SettingsField::KeybindingsPath => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.import_shortcuts(&path);
                self.settings_blur();
            }
            SettingsField::DictationEndpoint => {
                let endpoint = self.app.settings_ui.text(field).to_owned();
                self.set_dictation_endpoint(&endpoint);
                self.settings_blur();
            }
            SettingsField::DictationModel => {
                let model = self.app.settings_ui.text(field).to_owned();
                self.set_dictation_model(&model);
                self.settings_blur();
            }
            SettingsField::DictationWhisperModel => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.set_dictation_whisper_model(&path);
                self.settings_blur();
            }
            SettingsField::TelemetryEndpoint | SettingsField::CrashEndpoint => {
                self.settings_save_endpoint(field);
            }
            SettingsField::OrchestrationPrompt => {
                let prompt = self.app.settings_ui.text(field).to_owned();
                self.orchestration_set_prompt(&prompt);
                self.settings_blur();
            }
            SettingsField::OrchestrationDepth => self.settings_blur(),
            _ => {}
        }
    }

    pub(super) fn settings_field_escape(&mut self, field: SettingsField) -> bool {
        match field {
            SettingsField::Search => {
                if self.app.settings_ui.query().is_empty() {
                    self.settings_blur();
                    return false;
                }
                self.settings_clear_query();
            }
            SettingsField::MobileMachineName => {
                let name = self.app.settings_ui.text(field).trim().to_owned();
                self.set_mobile_machine_name(name);
                self.settings_blur();
            }
            SettingsField::PluginSearch
            | SettingsField::BotName
            | SettingsField::BotInstructions
            | SettingsField::BotMemoryAdd
            | SettingsField::BotTokenA
            | SettingsField::BotTokenB
            | SettingsField::BotTokenC
            | SettingsField::BotAvatarPath
            | SettingsField::BotChats
            | SettingsField::BotUsers
            | SettingsField::BotScopePath
            | SettingsField::BotCron
            | SettingsField::BotPrompt
            | SettingsField::BotItemAdd
            | SettingsField::BotItemTitle
            | SettingsField::BotItemDetail
            | SettingsField::BotItemComment
            | SettingsField::BotItemLink
            | SettingsField::BotItemDue
            | SettingsField::BotLookSchedule
            | SettingsField::BotLookPrompt
            | SettingsField::BotRoomName
            | SettingsField::BotRoomChat
            | SettingsField::BotTools
            | SettingsField::BotMcpServers
            | SettingsField::BotPrRepos
            | SettingsField::BotPrToken
            | SettingsField::BotWebhookSecret => self.settings_blur(),
            SettingsField::BotTemplateSearch => self.bots_close_templates(),
            SettingsField::PluginSource | SettingsField::PluginValue => {
                self.ext.plugin_host.editing = None;
                self.settings_blur();
            }
            SettingsField::TerminalShell
            | SettingsField::McpCatalogSearch
            | SettingsField::ColorSchemePath
            | SettingsField::ProfileImportPath
            | SettingsField::KeybindingsPath
            | SettingsField::DictationEndpoint
            | SettingsField::DictationModel
            | SettingsField::DictationWhisperModel
            | SettingsField::TelemetryEndpoint
            | SettingsField::CrashEndpoint
            | SettingsField::OrchestrationPrompt => self.settings_blur(),
            SettingsField::OrchestrationDepth => {
                self.orchestration_sync_depth_field();
                self.settings_blur();
            }
            SettingsField::AccountName
            | SettingsField::AccountBaseUrl
            | SettingsField::AccountKeys
            | SettingsField::AccountModel
            | SettingsField::AccountModels
            | SettingsField::IntegrationUrl
            | SettingsField::IntegrationUser
            | SettingsField::IntegrationToken
            | SettingsField::IntegrationWorkspace
            | SettingsField::IntegrationProject
            | SettingsField::IntegrationClientId => self.settings_blur(),
            SettingsField::RepoBase
            | SettingsField::RepoPrefix
            | SettingsField::RepoScript
            | SettingsField::RepoTimeout
            | SettingsField::RepoGlobs
            | SettingsField::RepoRun
            | SettingsField::RepoEnv
            | SettingsField::QuickLabel
            | SettingsField::QuickCommand
            | SettingsField::BrowserHome
            | SettingsField::BrowserUserAgent
            | SettingsField::BrowserCookieFile
            | SettingsField::HttpProxyUrl
            | SettingsField::HttpProxyBypass
            | SettingsField::GitBranchPrefix
            | SettingsField::GitCommitHint
            | SettingsField::GitCommitPrompt
            | SettingsField::GitDefaultBase
            | SettingsField::RemoteLabel
            | SettingsField::RemoteHost
            | SettingsField::RemotePort
            | SettingsField::RemoteIdentity
            | SettingsField::RemoteJump
            | SettingsField::WorktreeRoot => self.settings_blur(),
            SettingsField::WorkspaceDir => {
                self.prefill_workspace_dir();
                self.settings_blur();
            }
            SettingsField::OpenInLabel | SettingsField::OpenInCommand => {
                self.app.settings_ui.general_pages.editing_app = None;
                self.app.settings_ui.custom_draft = None;
                self.settings_blur();
            }
            SettingsField::ShortcutSearch => {
                if self.app.settings_ui.text(field).is_empty() {
                    self.settings_blur();
                } else {
                    self.settings_set_text(field, "");
                }
            }
            _ => self.mcp_form_close(),
        }
        true
    }

    /// Chords while a settings field has focus: paste and the delete-line/word shortcuts edit
    /// the field. Every other chord is consumed unless the app owns it.
    pub(crate) fn settings_field_chord(&mut self, chord: Chord) -> bool {
        let mods = chord.mods;
        let (shift, alt, cmd) = (mods.shift, mods.alt, mods.cmd);
        match chord.key {
            ChordKey::Char('v') if cmd => {
                if let Some(text) = self.host.clipboard.text() {
                    let line: String = text
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect();
                    self.edit_settings_field(|inner| {
                        inner.insert(&line);
                    });
                }
                true
            }
            ChordKey::Backspace if cmd => {
                self.edit_settings_field(|inner| {
                    inner.delete_to_line_start();
                });
                true
            }
            ChordKey::Backspace if alt => {
                self.edit_settings_field(|inner| {
                    inner.delete_word_back();
                });
                true
            }
            ChordKey::Delete if alt => {
                self.edit_settings_field(|inner| {
                    inner.delete_word_forward();
                });
                true
            }
            ChordKey::Left
            | ChordKey::Right
            | ChordKey::Up
            | ChordKey::Down
            | ChordKey::Home
            | ChordKey::End => {
                let right = matches!(chord.key, ChordKey::Right | ChordKey::End | ChordKey::Down);
                let line = matches!(chord.key, ChordKey::Home | ChordKey::End);
                self.edit_settings_field(|inner| {
                    inner.set_preedit("");
                    match (cmd, alt, line, right) {
                        (true, _, _, true) => inner.move_line_end(shift),
                        (true, _, _, false) => inner.move_line_start(shift),
                        (_, true, _, true) => inner.move_word_right(shift),
                        (_, true, _, false) => inner.move_word_left(shift),
                        (_, _, _, true) => inner.move_right(shift),
                        (_, _, _, false) => inner.move_left(shift),
                    }
                });
                true
            }
            ChordKey::Char('a') if cmd => {
                self.edit_settings_field(|inner| inner.select_all());
                true
            }
            ChordKey::Char('c') if cmd => {
                if let Some(text) = self
                    .app
                    .settings_ui
                    .focus
                    .and_then(|field| self.app.settings_ui.field(field))
                    .and_then(|inner| inner.copy().map(str::to_owned))
                {
                    self.clipboard_set(&text);
                }
                true
            }
            ChordKey::Char('x') if cmd => {
                if let Some(text) = self
                    .app
                    .settings_ui
                    .focus
                    .and_then(|field| self.app.settings_ui.field(field))
                    .and_then(|inner| inner.copy().map(str::to_owned))
                {
                    self.clipboard_set(&text);
                    self.edit_settings_field(|inner| {
                        inner.cut();
                    });
                }
                true
            }
            ChordKey::Char('z') if cmd => {
                if shift {
                    self.edit_settings_field(|inner| {
                        inner.redo();
                    });
                } else {
                    self.edit_settings_field(|inner| {
                        inner.undo();
                    });
                }
                true
            }
            _ => false,
        }
    }

    /// Per-frame upkeep: apply a scroll the view resolved, expire the highlight and the armed
    /// confirmation. True when something visible changed.
    pub(crate) fn poll_settings_ui(&mut self) -> bool {
        let mut changed = false;
        let now = self.store.clock.now();
        if let Some(y) = self.app.settings_ui.resolved_scroll.take()
            && self.app.settings_ui.pending_anchor.take().is_some()
        {
            let target = (y - 16.0).max(0.0).min(self.max_settings_scroll());
            if self.reduce_motion_effective() || self.host.scene_snap_scrolls {
                self.layout.settings_scroll = target;
                self.frame.settings_glide = None;
            } else {
                self.frame.settings_glide = Some(crate::ScrollGlide {
                    from: self.layout.settings_scroll,
                    to: target,
                    start: self.store.clock.now(),
                    duration: 0.2,
                });
            }
            changed = true;
        }
        if let Some(glide) = self.frame.settings_glide {
            let (value, done) = glide.step(self.store.clock.now());
            self.layout.settings_scroll = value.max(0.0).min(self.max_settings_scroll());
            if done {
                self.frame.settings_glide = None;
            }
            changed = true;
        }
        // A scene shows one instant: however long a loaded machine takes to render it, the
        // highlight and the armed confirmation it was set up with stay.
        if !self.host.scene_fixed
            && self
                .app
                .settings_ui
                .highlight
                .is_some_and(|(_, since)| now.saturating_duration_since(since) >= HIGHLIGHT)
        {
            self.app.settings_ui.highlight = None;
            changed = true;
        }
        if !self.host.scene_fixed
            && self
                .app
                .settings_ui
                .confirm
                .as_ref()
                .is_some_and(|(_, since)| now.saturating_duration_since(*since) >= CONFIRM_WINDOW)
        {
            self.app.settings_ui.confirm = None;
            changed = true;
        }
        changed |= self.poll_settings_mobile();
        changed |= self.poll_emulator();
        changed |= self.poll_emulator_screen();
        changed |= self.poll_auto_fetch();
        changed |= self.land_folder_picker();
        changed
    }

    pub(super) fn enter_settings_pane(&mut self, pane: SettingsPane) {
        if let Some(on_open) = pane.spec().on_open {
            on_open(self);
        }
    }

    /// Short note for the status line.
    pub(crate) fn settings_note(&mut self, text: impl Into<String>) {
        self.status = StatusMessage::info(text.into());
    }
}

// --- settings shell: keyboard navigation of the sidebar ---
impl State {
    /// Keys over the Settings page while no field or dropdown owns the keyboard: Up and Down
    /// walk the pane list (or the search results), Enter opens the chosen result and a printable
    /// key starts a search.
    pub(crate) fn settings_nav_key(&mut self, key: &KeyInput) -> bool {
        if self.center_tab() != CenterTab::Settings
            || self.app.settings_ui.focus.is_some()
            || self.app.settings_ui.open_select.is_some()
        {
            return false;
        }
        let searching = !self.app.settings_ui.query().trim().is_empty();
        match key {
            KeyInput::Up | KeyInput::Down => {
                let forward = matches!(key, KeyInput::Down);
                if searching {
                    let count = self.app.settings_ui.results().len();
                    if count > 0 {
                        let step = if forward { 1 } else { count - 1 };
                        self.app.settings_ui.result_index =
                            (self.app.settings_ui.result_index + step) % count;
                    }
                    return true;
                }
                // The order the sidebar lists them: by group, then as declared.
                let panes: Vec<SettingsPane> = SettingsGroup::ALL
                    .into_iter()
                    .flat_map(|group| {
                        SettingsPane::ALL
                            .into_iter()
                            .filter(move |pane| pane.group() == group)
                    })
                    .filter(|p| {
                        *p != SettingsPane::Shortcuts || self.app.settings_ui.shortcuts_available
                    })
                    .collect();
                let at = panes
                    .iter()
                    .position(|p| *p == self.app.settings_ui.pane)
                    .unwrap_or(0);
                let next = if forward {
                    (at + 1) % panes.len()
                } else {
                    (at + panes.len() - 1) % panes.len()
                };
                let open = self.app.settings_ui.nav_open;
                self.settings_select_pane(panes[next]);
                self.app.settings_ui.nav_open = open;
                true
            }
            KeyInput::Enter if searching => {
                let index = self.app.settings_ui.result_index;
                self.settings_activate_result(index);
                true
            }
            KeyInput::Text(text)
                if !text.trim().is_empty() && text.chars().all(|ch| !ch.is_control()) =>
            {
                self.settings_focus_field(SettingsField::Search);
                self.settings_field_key(key);
                true
            }
            _ => false,
        }
    }
}
