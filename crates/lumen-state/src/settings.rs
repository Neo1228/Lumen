//! Settings tab and preference setters. The page's navigation, search, MCP editor, doctor and
//! pairing state live in the submodules.

mod emulator;
mod experimental;
mod general_pages;
use crate::persist::SharedSettings;
pub(crate) use general_pages::{folder_chooser, run_folder_chooser};
mod general_prefs;
mod integrations;
mod mcp;
pub(crate) mod mcp_auth;
mod mobile;
mod nav;
mod network;
mod prefs;
pub(crate) mod quick_commands;
mod repo;
mod scene_pass;
mod search_entries;
mod secrets_status;
mod select;
mod ssh_import;
mod system;
mod themes;
mod transfer;
mod window_chrome;
mod workflow;

pub use crate::pane_kinds::SettingsPane;
pub use experimental::{
    DEFAULT_REMOTE_PORT, FeatureFlag, MAX_REMOTE_HOSTS, RemoteHost, valid_host,
};
pub(crate) use experimental::{host_address, host_login};
#[cfg(test)]
pub(crate) use experimental::{valid_identity_file, valid_jump_host};
pub(crate) use general_pages::GeneralFile;
pub use general_pages::{HiddenWorktree, SettingsSub};
pub use general_prefs::{AUTO_SAVE_PAUSE, TabOrder, TabSwitcherItem, TabSwitcherView};
pub use integrations::{AccountRow, Chip, DeviceUi, IntegrationsUi, ProviderState};
pub use mcp::{
    MCP_CATALOG, McpCatalogEntry, McpEntry, McpForm, McpNote, McpTransport, McpUi,
    WorkspaceMcpTrust, quote_word, split_words,
};
pub use mcp_auth::McpAuth;
pub(crate) use mcp_auth::install_token_source;
pub(crate) use mobile::is_loopback_url;
pub use mobile::{MobileUi, tailnet_diagnosis_text};
pub use nav::{
    Confirm, SEARCH_RESULT_LIMIT, SETTINGS_ALIASES, SettingsField, SettingsGroup, SettingsHit,
    SettingsMatch, SettingsUi, search_settings, settings_row_shown,
};
pub use prefs::{
    AUTO_SAVE_DELAY_DEFAULT, AUTO_SAVE_DELAY_MAX, AUTO_SAVE_DELAY_MIN, AUTO_SAVE_DELAY_STEP,
    DiffDefaultView, EDITOR_FONT_DEFAULT, EDITOR_FONT_MAX, EDITOR_FONT_MIN, EDITOR_LINE_HEIGHT_MAX,
    EDITOR_LINE_HEIGHT_MIN, EDITOR_WEIGHT_DEFAULT, EDITOR_WEIGHT_MAX, EDITOR_WEIGHT_MIN,
    EditorEndOfLine, EditorLigatures, Lang, MarkdownDefaultView, NotifyEvent, NotifySound, Prefs,
    ReduceMotion, TERMINAL_FONT_DEFAULT, TERMINAL_FONT_MAX, TERMINAL_FONT_MIN,
    TERMINAL_LINE_HEIGHT_DEFAULT, TERMINAL_LINE_HEIGHT_MAX, TERMINAL_LINE_HEIGHT_MIN,
    TERMINAL_SCROLLBACK_CHOICES, TerminalFontFamily,
};
pub use quick_commands::{
    QuickEditor, QuickEditorError, QuickEditorField, build_quick_command, quick_matches,
};
pub use search_entries::{SETTINGS_ENTRIES, SettingsEntry};
#[cfg(test)]
pub(crate) use system::parse_doctor;
pub use system::{
    DoctorState, GitFacts, PrivacySecrets, PrivacyUi, RepoEnvRow, SavedApproval, ToolProbe,
};
pub use themes::{LoadedTheme, TerminalSchemeColors, ThemeFile};
pub use transfer::{EditorPreview, PreviewLine};
pub use window_chrome::MenuBarMode;
pub use workflow::{
    ARTIFACT_LIMIT_CHOICES, ARTIFACT_PREVIEW_CHOICES, FETCH_MINUTES_CHOICES, SearchEngine,
    WorkflowPrefs,
};

use lumen_provider::{Effort, Permission};

use crate::PageKind;
use lumen_integrations::keepawake::KeepAwakeMode;
use lumen_terminal::terminal::TerminalSession;

use crate::State;
use crate::status::StatusMessage;
use crate::types::{CenterTab, PickerKind};
use lumen_i18n::Arg;

impl State {
    pub fn show_settings(&mut self) {
        // Read before the menu closes: Settings opened from a rail menu returns to its button.
        if self.page() != Some(PageKind::Settings) {
            let menu = self.frame.context_menu.as_ref().and_then(|c| c.key.clone());
            self.app.settings_ui.rail_focus = menu
                .or_else(|| self.composer.fields.kb_focus.clone())
                .filter(|key| key.starts_with("rail."));
        }
        self.note_feature("settings");
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.route_to_page(PageKind::Settings);
        self.save();
    }

    pub(crate) fn close_settings(&mut self) {
        if self.page() == Some(PageKind::Settings) {
            self.close_page();
        }
    }

    pub(super) fn toggle_settings(&mut self) {
        if self.center_tab() == CenterTab::Settings {
            self.close_page();
        } else {
            self.show_settings();
        }
    }

    /// The chosen model is gone: take its provider's own default, and another provider's only when
    /// this one has none to offer. Says so, unless nothing was chosen yet.
    fn replace_missing_model(&mut self) {
        let (provider, model) = (&self.models.provider, &self.models.model);
        let registry = &self.models.providers;
        let own = |spec: &&lumen_provider::ModelSpec| spec.provider == *provider && spec.available;
        let fallback = registry
            .find(provider, "default")
            .filter(own)
            .or_else(|| registry.models().iter().find(own))
            .or_else(|| registry.default_model())
            .cloned();
        let Some(fallback) = fallback else {
            return;
        };
        if !provider.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::text_args(
                self.lang(),
                "chat_agents.model.gone",
                &[
                    ("model", Arg::Str(model)),
                    ("fallback", Arg::Str(&fallback.label)),
                    ("provider", Arg::Str(&fallback.provider_label)),
                ],
            ));
        }
        if fallback.provider != self.models.provider {
            self.models.provider = fallback.provider;
            self.models.model_auto = true;
        }
        self.models.model = fallback.id;
    }

    pub(super) fn ensure_valid_model(&mut self) {
        let found = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
            .is_some();
        // A saved provider that is not answering right now (a local server that is off, a CLI
        // that was removed) stays the choice; only an empty one or a retired model id moves.
        let movable = self.models.provider.is_empty()
            || self
                .models
                .providers
                .models()
                .iter()
                .any(|spec| spec.provider == self.models.provider);
        if !found && movable {
            self.replace_missing_model();
        }
        let efforts = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
            .map(|m| m.efforts.clone())
            .unwrap_or_else(|| vec![self.models.effort]);
        if !efforts.is_empty() && !efforts.contains(&self.models.effort) {
            self.models.effort = if efforts.contains(&Effort::High) {
                Effort::High
            } else {
                efforts.first().copied().unwrap_or(Effort::High)
            };
        }
    }

    pub fn filtered_models(&self) -> Vec<lumen_provider::ModelSpec> {
        if !self.has_connection() {
            return Vec::new();
        }
        let query = self.palette.picker_query.trim().to_lowercase();
        let mut shown: Vec<lumen_provider::ModelSpec> = self
            .models
            .providers
            .models()
            .iter()
            .filter(|model| {
                if let Some(only) = self.transcript.chat_extras.provider_filter.as_deref()
                    && model.provider != only
                {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                let haystack = format!(
                    "{} {} {} {}",
                    model.provider, model.provider_label, model.id, model.label
                )
                .to_lowercase();
                query.split_whitespace().all(|term| haystack.contains(term))
            })
            .cloned()
            .collect();
        // A typed id the lists do not have can still be used.
        let typed = self.palette.picker_query.trim();
        if !typed.is_empty() && !shown.iter().any(|model| model.id == typed) {
            let only = self.transcript.chat_extras.provider_filter.as_deref();
            shown.extend(
                self.models
                    .providers
                    .custom_model_targets(typed)
                    .into_iter()
                    .filter(|model| only.is_none_or(|only| model.provider == only))
                    .map(|mut model| {
                        model.label = lumen_i18n::tr_args(
                            "chat_agents.model.custom",
                            &[("id", Arg::Str(typed))],
                        );
                        model
                    }),
            );
        }
        shown
    }

    pub fn select_model(&mut self, provider: &str, model: &str) {
        if self.models.providers.find(provider, model).is_none()
            && let Some(registry) = self.models.providers.with_custom_model(provider, model)
        {
            self.models.providers = std::sync::Arc::new(registry);
        }
        self.models.model_auto = false;
        self.models.chat_only_picked = provider == "opengateway";
        self.list_agent_options(provider);
        let Some(spec) = self.models.providers.find(provider, model) else {
            self.status = StatusMessage::error(lumen_i18n::text_args(
                self.lang(),
                "state.settings.unknown_model",
                &[("provider", Arg::Str(provider)), ("model", Arg::Str(model))],
            ));
            return;
        };
        self.models.provider = spec.provider.clone();
        self.models.model = spec.id.clone();
        if !spec.efforts.contains(&self.models.effort) {
            self.models.effort = if spec.efforts.contains(&Effort::High) {
                Effort::High
            } else {
                spec.efforts.first().copied().unwrap_or(Effort::High)
            };
        }
        self.status = StatusMessage::from(if spec.available {
            lumen_i18n::text_args(
                self.lang(),
                "state.settings.model_selected",
                &[
                    ("provider", Arg::Str(&spec.provider_label)),
                    ("model", Arg::Str(&spec.label)),
                ],
            )
        } else {
            lumen_i18n::text_args(
                self.lang(),
                "state.settings.unavailable",
                &[
                    ("provider", Arg::Str(&spec.provider_label)),
                    ("note", Arg::Str(&spec.note)),
                ],
            )
        });
        self.setup_note_model_chosen();
        self.palette.picker = PickerKind::None;
        self.save();
    }

    pub fn select_effort(&mut self, effort: Effort) {
        let allowed = self
            .selected_model()
            .map(|m| m.efforts.contains(&effort))
            .unwrap_or(true);
        if allowed {
            self.models.effort = effort;
            self.status = StatusMessage::info(lumen_i18n::text_args(
                self.lang(),
                "state.settings.effort",
                &[("value", Arg::Str(&lumen_i18n::tr_source(effort.label())))],
            ));
        } else {
            self.status = StatusMessage::info(lumen_i18n::text_args(
                self.lang(),
                "state.settings.effort_unsupported",
                &[
                    ("value", Arg::Str(&lumen_i18n::tr_source(effort.label()))),
                    ("model", Arg::Str(&self.model_label())),
                ],
            ));
        }
        self.palette.picker = PickerKind::None;
        self.save();
    }

    /// What the permission controls offer: the values to choose from, and before them the
    /// refusing one an older release left in force.
    #[must_use]
    pub fn permission_choices(&self) -> Vec<Permission> {
        Some(self.models.permission)
            .filter(|now| !Permission::OFFERED.contains(now))
            .into_iter()
            .chain(Permission::OFFERED)
            .collect()
    }

    /// Choose what agents may do without asking, from the next turn on.
    pub fn select_permission(&mut self, permission: Permission) {
        self.palette.picker = PickerKind::None;
        if let Some(reason) = self.permission_lock(permission) {
            self.status = StatusMessage::error(reason);
            return;
        }
        self.models.permission = permission;
        self.keep_run_permission();
        self.report_permission();
    }

    fn report_permission(&mut self) {
        let name = lumen_i18n::tr(self.models.permission.label_id());
        self.status = StatusMessage::info(lumen_i18n::text_args(
            self.lang(),
            "state.settings.permission",
            &[("value", Arg::Str(&name))],
        ));
    }

    /// The permission a command line or a remote client names for this process. `unattended`:
    /// nobody can answer a card, so what would ask is refused at once. A permission the policy
    /// does not allow is taken as it is; its turns do not start. The store keeps the choice it
    /// holds, unless [`Self::keep_run_permission`] follows.
    pub fn set_run_permission(&mut self, permission: Permission, unattended: bool) {
        self.models.permission = permission;
        self.chat.unattended = unattended;
        self.store.permission_of_run = true;
        self.report_permission();
    }

    /// The person chose the permission in force: it is the one to store.
    pub fn keep_run_permission(&mut self) {
        self.store.permission_of_run = false;
        self.save();
    }

    fn keepawake_active(&self) -> bool {
        self.attention.keepawake_held()
    }

    pub(super) fn sync_keepawake(&mut self) -> bool {
        let want = match self.attention.keepawake_mode {
            KeepAwakeMode::Off => false,
            KeepAwakeMode::Always => true,
            // "Agent" mode: awake only while an agent turn runs; add a live terminal command.
            KeepAwakeMode::Busy => {
                self.is_active()
                    || self
                        .terms
                        .term
                        .session
                        .as_ref()
                        .is_some_and(TerminalSession::foreground_busy)
            }
        };
        self.attention.hold_keepawake(want)
    }

    pub(super) fn toggle_keepawake(&mut self) {
        self.attention.keepawake_mode = match self.attention.keepawake_mode {
            KeepAwakeMode::Off => KeepAwakeMode::Busy,
            KeepAwakeMode::Busy => KeepAwakeMode::Off,
            KeepAwakeMode::Always => KeepAwakeMode::Off,
        };
        self.sync_keepawake();
        self.status = StatusMessage::info(lumen_i18n::text_args(
            self.lang(),
            "state.settings.keep_awake",
            &[("value", Arg::Str(self.attention.keepawake_mode.label()))],
        ));
        self.save();
    }

    pub fn set_keepawake_mode(&mut self, mode: KeepAwakeMode) {
        self.attention.keepawake_mode = mode;
        self.sync_keepawake();
        self.status = StatusMessage::info(lumen_i18n::text_args(
            self.lang(),
            "state.settings.keep_awake",
            &[("value", Arg::Str(mode.label()))],
        ));
        self.save();
    }

    pub(super) fn handle_keepawake_command(&mut self, rest: &str) {
        if rest.is_empty() {
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.keep_awake_active_usage_keepawake_off_bu",
                &[
                    ("a1", &self.attention.keepawake_mode.label()),
                    ("a2", &(if self.keepawake_active() { "yes" } else { "no" })),
                ],
            ));
            return;
        }
        if let Some(mode) = KeepAwakeMode::parse(rest) {
            self.attention.keepawake_mode = mode;
            self.sync_keepawake();
            self.status = StatusMessage::info(lumen_i18n::text_args(
                self.lang(),
                "state.settings.keep_awake",
                &[("value", Arg::Str(mode.label()))],
            ));
            self.save();
        } else {
            self.push_system("Usage: /keepawake <off|busy|always>");
        }
    }

    pub fn set_notifications(&mut self, enabled: bool) {
        self.attention.notifications = enabled;
        let id = if self.attention.notifications {
            "state.settings.notifications_on"
        } else {
            "state.settings.notifications_off"
        };
        self.status = StatusMessage::info(lumen_i18n::text(self.lang(), id));
        self.save();
    }

    pub fn set_vim_mode(&mut self, enabled: bool) {
        self.code.vim_mode = enabled;
        let id = if enabled {
            "state.settings.vim_on"
        } else {
            "state.settings.vim_off"
        };
        self.status = StatusMessage::info(lumen_i18n::text(self.lang(), id));
        self.save();
    }

    /// Whether the changed-files summary shows under a settled turn.
    #[must_use]
    pub fn turn_diffs_shown(&self) -> bool {
        !self.transcript.hide_turn_diffs
    }

    /// Show or hide the changed-files summary under every turn (the card's Hide button turns it
    /// off; Settings turns it back on).
    pub fn set_turn_diffs_shown(&mut self, shown: bool) {
        self.transcript.hide_turn_diffs = !shown;
        self.status = StatusMessage::info(lumen_i18n::tr(if shown {
            "state.settings.turn_diffs_on"
        } else {
            "state.settings.turn_diffs_off"
        }));
        self.save();
    }

    pub fn set_format_on_save(&mut self, enabled: bool) {
        self.code.format_on_save = enabled;
        let id = if enabled {
            "state.settings.format_on_save_on"
        } else {
            "state.settings.format_on_save_off"
        };
        self.status = StatusMessage::info(lumen_i18n::text(self.lang(), id));
        self.save();
    }

    /// Let the JSON and YAML language servers download schemas, or stop them. Running servers
    /// are stopped so the next file opened starts them with the new choice.
    pub fn set_remote_schemas(&mut self, enabled: bool) {
        self.code.remote_schemas = enabled;
        self.lsp_stop_parked();
        self.lsp_stop_session();
        self.lsp_open_editor();
        self.save();
    }

    /// `/notify quiet [on|off|HH:MM-HH:MM]`.
    fn notify_quiet_command(&mut self, tail: &str) {
        let arg = tail.to_ascii_lowercase();
        if arg.is_empty() {
            self.set_quiet_hours(!self.app.settings_ui.prefs.quiet_hours);
        } else if matches!(arg.as_str(), "on" | "true" | "1") {
            self.set_quiet_hours(true);
        } else if matches!(arg.as_str(), "off" | "false" | "0") {
            self.set_quiet_hours(false);
        } else if let Some((start, end)) = tail.split_once('-')
            && let (Some(start), Some(end)) = (
                crate::notify::parse_minutes_of_day(start),
                crate::notify::parse_minutes_of_day(end),
            )
        {
            self.set_quiet_hours_range(start, end);
            self.set_quiet_hours(true);
        } else {
            self.push_system(lumen_i18n::tr(
                "korean.msg.usage_notify_quiet_on_off_hh_mm_hh_mm",
            ));
        }
    }

    pub(super) fn handle_notify_command(&mut self, rest: &str) {
        let raw = rest.trim();
        let rest = raw.to_ascii_lowercase();
        if rest.is_empty() {
            let usage = {
                let prefs = &self.app.settings_ui.prefs;
                lumen_i18n::tr_with(
                    "korean.msg.desktop_notifications_do_not_disturb_qui",
                    &[
                        (
                            "a1",
                            &(if self.attention.notifications {
                                "on"
                            } else {
                                "off"
                            }),
                        ),
                        ("a2", &(if prefs.dnd { "on" } else { "off" })),
                        ("a3", &(if prefs.quiet_hours { "on" } else { "off" })),
                        (
                            "a4",
                            &(crate::notify::format_quiet_window(
                                prefs.quiet_start,
                                prefs.quiet_end,
                            )),
                        ),
                    ],
                )
            };
            self.push_system(usage);
            return;
        }
        let (head_raw, tail) = raw
            .split_once(char::is_whitespace)
            .map_or((raw, ""), |(head, tail)| (head, tail.trim()));
        let head = head_raw.to_ascii_lowercase();
        match head.as_str() {
            "on" | "true" | "1" => {
                self.attention.notifications = true;
                self.status = StatusMessage::info(lumen_i18n::text(
                    self.lang(),
                    "state.settings.notifications_on",
                ));
                self.save();
            }
            "off" | "false" | "0" => {
                self.attention.notifications = false;
                self.status = StatusMessage::info(lumen_i18n::text(
                    self.lang(),
                    "state.settings.notifications_off",
                ));
                self.save();
            }
            "dnd" => {
                let on = match tail.to_ascii_lowercase().as_str() {
                    "" => !self.app.settings_ui.prefs.dnd,
                    "on" | "true" | "1" => true,
                    "off" | "false" | "0" => false,
                    _ => {
                        self.push_system(lumen_i18n::tr("korean.msg.usage_notify_dnd_on_off"));
                        return;
                    }
                };
                self.set_dnd(on);
            }
            "quiet" => self.notify_quiet_command(tail),
            "mute" => {
                if tail.is_empty() {
                    let key = self.ws.cwd.to_string_lossy().into_owned();
                    self.attention.mute(key);
                    self.status = StatusMessage::info(lumen_i18n::text(
                        self.lang(),
                        "state.settings.workspace_muted",
                    ));
                    self.save();
                } else {
                    let path = raw[head_raw.len()..].trim().to_owned();
                    self.set_workspace_muted_path(&path, true);
                }
            }
            "unmute" => {
                if tail.is_empty() {
                    let key = self.ws.cwd.to_string_lossy().into_owned();
                    self.attention.set_muted(&key, false);
                    self.status = StatusMessage::info(lumen_i18n::text(
                        self.lang(),
                        "state.settings.workspace_unmuted",
                    ));
                    self.save();
                } else {
                    let path = raw[head_raw.len()..].trim().to_owned();
                    self.set_workspace_muted_path(&path, false);
                }
            }
            _ => self.push_system(lumen_i18n::tr(
                "korean.msg.usage_notify_on_off_dnd_on_off_quiet_on",
            )),
        }
    }

    /// The next of the three values a key may reach: a person picks by name what runs commands
    /// unasked.
    pub(super) fn cycle_permission(&mut self) {
        const CYCLE: [Permission; 3] = [Permission::Plan, Permission::Ask, Permission::Edit];
        let next = CYCLE
            .iter()
            .position(|value| *value == self.models.permission)
            .map_or(0, |at| at + 1);
        if let Some(value) = (0..CYCLE.len())
            .filter_map(|step| CYCLE.get((next + step) % CYCLE.len()))
            .find(|value| self.permission_lock(**value).is_none())
        {
            self.models.permission = *value;
        }
        self.report_permission();
        self.palette.picker = PickerKind::None;
        self.save();
    }

    /// Step the UI zoom for the Appearance stepper.
    pub fn step_ui_zoom(&mut self, delta: f32) {
        self.zoom_by(delta);
    }

    /// Reset the UI zoom to 100%.
    pub fn reset_ui_zoom(&mut self) {
        self.set_zoom(1.0);
    }

    /// Sidebar width in pixels, kept to the resizable range.
    pub fn set_sidebar_width(&mut self, width: f32) {
        let clamped = width.clamp(
            lumen_core::layout::LEFT_SIDEBAR_MIN,
            lumen_core::layout::LEFT_SIDEBAR_MAX,
        );
        if (clamped - self.layout.sidebar_width).abs() > f32::EPSILON {
            self.layout.sidebar_width = clamped;
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.sidebar_width_px_px",
                &[("px", Arg::Str(&format!("{:.0}", self.layout.sidebar_width)))],
            ));
            self.save();
        }
    }

    /// Step the sidebar width by `delta` pixels for the Appearance stepper.
    pub fn step_sidebar_width(&mut self, delta: f32) {
        self.set_sidebar_width(self.layout.sidebar_width + delta);
    }

    /// Restore the default sidebar width.
    pub fn reset_sidebar_width(&mut self) {
        self.set_sidebar_width(crate::persist::default_sidebar_width());
    }

    /// Follow the OS appearance (`true`) or return to the stored dark/light choice.
    pub fn set_theme_follow_system(&mut self, follow: bool) {
        let ui = &mut self.app.settings_ui;
        ui.prefs.follow_system_theme = follow;
        ui.os_follow_theme
            .store(follow, std::sync::atomic::Ordering::Relaxed);
        if follow && let Some(now) = crate::os::read_os_dark() {
            ui.os_dark.store(now, std::sync::atomic::Ordering::Relaxed);
        }
        ui.os_dark_seen
            .set(ui.os_dark.load(std::sync::atomic::Ordering::Relaxed));
        if follow && !ui.prefs.theme_id.is_empty() {
            ui.prefs.theme_id.clear();
        }
        let saved = ui.prefs.save(&self.host.data_dir);
        self.save();
        self.report_save(saved);
    }

    pub fn set_theme(&mut self, dark: bool) {
        if self.app.settings_ui.prefs.follow_system_theme {
            self.set_theme_follow_system(false);
        }
        self.app.theme_dark = dark;
        let mut saved = Ok(());
        if !self.app.settings_ui.prefs.theme_id.is_empty() {
            self.app.settings_ui.prefs.theme_id.clear();
            saved = self.app.settings_ui.prefs.save(&self.host.data_dir);
        }
        let id = if dark {
            "state.settings.theme_dark"
        } else {
            "state.settings.theme_light"
        };
        self.status = StatusMessage::from(lumen_i18n::text(self.lang(), id));
        self.save();
        self.report_save(saved);
    }

    pub fn toggle_details(&mut self, key: String) {
        if !self.transcript.expanded_details.remove(&key) {
            self.transcript.expanded_details.insert(key);
        }
    }
}
