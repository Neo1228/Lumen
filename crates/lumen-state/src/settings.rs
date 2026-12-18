//! Settings tab and preference setters. The page's navigation, search, MCP editor, doctor and
//! pairing state live in the submodules.

mod mcp;
mod mobile;
mod nav;
mod prefs;
mod system;

pub use mcp::{McpEntry, McpForm, McpTransport, McpUi, WorkspaceMcpTrust, quote_word, split_words};
pub use mobile::MobileUi;
pub use nav::{
    Confirm, SEARCH_RESULT_LIMIT, SETTINGS_ENTRIES, SettingsEntry, SettingsField, SettingsGroup,
    SettingsHit, SettingsPane, SettingsUi, search_settings,
};
pub use prefs::{
    Density, EDITOR_FONT_DEFAULT, EDITOR_FONT_MAX, EDITOR_FONT_MIN, Lang, NotifyEvent, Prefs,
    TERMINAL_FONT_DEFAULT, TERMINAL_FONT_MAX, TERMINAL_FONT_MIN, TERMINAL_SCROLLBACK_CHOICES,
};
pub use system::{DoctorState, GitFacts, PrivacyUi, ToolProbe};
#[cfg(test)]
pub(crate) use system::{doctor_script as doctor_script_for_test, parse_doctor};

use lumen_provider::{Effort, HarnessMode};

use lumen_core::tabs::TabKind;
use lumen_integrations::keepawake::{KeepAwakeGuard, KeepAwakeMode};
use lumen_terminal::terminal::TerminalSession;

use crate::State;
use crate::approvals::ApprovalMode;
use crate::status::StatusMessage;
use crate::types::{CenterTab, PickerKind};

impl State {
    pub fn show_settings(&mut self) {
        self.exit_edit_mode();
        self.picker = PickerKind::None;
        self.picker_query.clear();
        self.searching = false;
        self.bench.show_in_primary(TabKind::Settings);
        self.sync_open_tabs();
        self.save();
    }

    pub(super) fn close_settings(&mut self) {
        self.close_special_tab(TabKind::Settings);
        self.save();
    }

    pub(super) fn toggle_settings(&mut self) {
        if self.center_tab() == CenterTab::Settings {
            self.close_settings();
        } else {
            self.show_settings();
        }
    }

    pub(super) fn ensure_valid_model(&mut self) {
        let found = self.providers.find(&self.provider, &self.model).is_some();
        if !found {
            let fallback = self
                .providers
                .default_model()
                .map(|m| (m.provider.clone(), m.id.clone()));
            if let Some((provider, model)) = fallback {
                self.provider = provider;
                self.model = model;
            }
        }
        let efforts = self
            .providers
            .find(&self.provider, &self.model)
            .map(|m| m.efforts.clone())
            .unwrap_or_else(|| vec![self.effort]);
        if !efforts.is_empty() && !efforts.contains(&self.effort) {
            self.effort = if efforts.contains(&Effort::High) {
                Effort::High
            } else {
                efforts.first().copied().unwrap_or(Effort::High)
            };
        }
    }

    pub fn filtered_models(&self) -> Vec<lumen_provider::ModelSpec> {
        let query = self.picker_query.trim().to_lowercase();
        self.providers
            .models()
            .iter()
            .filter(|model| {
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
            .collect()
    }

    pub fn select_model(&mut self, provider: &str, model: &str) {
        let Some(spec) = self.providers.find(provider, model) else {
            self.status = StatusMessage::error(format!("Unknown model: {provider}/{model}"));
            return;
        };
        self.provider = spec.provider.clone();
        self.model = spec.id.clone();
        if !spec.efforts.contains(&self.effort) {
            self.effort = if spec.efforts.contains(&Effort::High) {
                Effort::High
            } else {
                spec.efforts.first().copied().unwrap_or(Effort::High)
            };
        }
        self.status = StatusMessage::from(if spec.available {
            format!("{} · {}", spec.provider_label, spec.label)
        } else {
            format!("Unavailable: {} · {}", spec.provider_label, spec.note)
        });
        self.picker = PickerKind::None;
        self.save();
    }

    pub fn select_effort(&mut self, effort: Effort) {
        let allowed = self
            .selected_model()
            .map(|m| m.efforts.contains(&effort))
            .unwrap_or(true);
        if allowed {
            self.effort = effort;
            self.status = StatusMessage::info(format!("Effort: {}", effort.label()));
        } else {
            self.status = StatusMessage::info(format!(
                "Effort {} is not supported by {}",
                effort.label(),
                self.model_label()
            ));
        }
        self.picker = PickerKind::None;
        self.save();
    }

    pub fn select_mode(&mut self, mode: HarnessMode) {
        self.mode = mode;
        self.status = StatusMessage::info(format!("Mode: {}", mode.label()));
        self.picker = PickerKind::None;
        self.save();
    }

    fn keepawake_active(&self) -> bool {
        self.keepawake_guard
            .as_ref()
            .is_some_and(KeepAwakeGuard::active)
    }

    pub(super) fn sync_keepawake(&mut self) -> bool {
        let want = match self.keepawake_mode {
            KeepAwakeMode::Off => false,
            KeepAwakeMode::Always => true,
            // "Agent" mode: awake only while an agent turn runs; add a live terminal command.
            KeepAwakeMode::Busy => {
                self.is_active()
                    || self
                        .term
                        .session
                        .as_ref()
                        .is_some_and(TerminalSession::foreground_busy)
            }
        };
        let mut changed = false;
        if want && self.keepawake_guard.is_none() {
            self.keepawake_guard = Some(KeepAwakeGuard::acquire());
            changed = true;
        } else if !want && self.keepawake_guard.is_some() {
            self.keepawake_guard = None;
            changed = true;
        }
        changed
    }

    pub(super) fn toggle_keepawake(&mut self) {
        self.keepawake_mode = match self.keepawake_mode {
            KeepAwakeMode::Off => KeepAwakeMode::Busy,
            KeepAwakeMode::Busy => KeepAwakeMode::Off,
            KeepAwakeMode::Always => KeepAwakeMode::Off,
        };
        self.sync_keepawake();
        self.status = StatusMessage::info(format!("Keep awake: {}", self.keepawake_mode.label()));
        self.save();
    }

    pub fn set_keepawake_mode(&mut self, mode: KeepAwakeMode) {
        self.keepawake_mode = mode;
        self.sync_keepawake();
        self.status = StatusMessage::info(format!("Keep awake: {}", mode.label()));
        self.save();
    }

    pub fn set_approval_mode(&mut self, mode: ApprovalMode) {
        self.approval_mode = mode;
        self.status = StatusMessage::info(format!("Approvals: {}", mode.label()));
        self.save();
    }

    pub(super) fn handle_keepawake_command(&mut self, rest: &str) {
        if rest.is_empty() {
            self.push_system(format!(
                "Keep awake: {} (active: {}) · usage: /keepawake off|busy|always",
                self.keepawake_mode.label(),
                if self.keepawake_active() { "yes" } else { "no" }
            ));
            return;
        }
        if let Some(mode) = KeepAwakeMode::parse(rest) {
            self.keepawake_mode = mode;
            self.sync_keepawake();
            self.status = StatusMessage::info(format!("Keep awake: {}", mode.label()));
            self.save();
        } else {
            self.push_system("Usage: /keepawake <off|busy|always>");
        }
    }

    pub fn set_notifications(&mut self, enabled: bool) {
        self.notifications = enabled;
        self.status = StatusMessage::info(format!(
            "Notifications {}",
            if self.notifications { "on" } else { "off" }
        ));
        self.save();
    }

    pub fn set_vim_mode(&mut self, enabled: bool) {
        self.vim_mode = enabled;
        self.status =
            StatusMessage::info(format!("Vim mode {}", if enabled { "on" } else { "off" }));
        self.save();
    }

    pub fn set_format_on_save(&mut self, enabled: bool) {
        self.format_on_save = enabled;
        self.status = StatusMessage::info(format!(
            "Format on save {}",
            if enabled { "on" } else { "off" }
        ));
        self.save();
    }

    pub(super) fn handle_notify_command(&mut self, rest: &str) {
        let rest = rest.trim().to_ascii_lowercase();
        if rest.is_empty() {
            self.push_system(format!(
                "Desktop notifications: {} · usage: /notify on|off",
                if self.notifications { "on" } else { "off" }
            ));
            return;
        }
        match rest.as_str() {
            "on" | "true" | "1" => {
                self.notifications = true;
                self.status = StatusMessage::info("Notifications on");
                self.save();
            }
            "off" | "false" | "0" => {
                self.notifications = false;
                self.status = StatusMessage::info("Notifications off");
                self.save();
            }
            "mute" => {
                let key = self.cwd.to_string_lossy().into_owned();
                if !self.muted_workspaces.contains(&key) {
                    self.muted_workspaces.push(key);
                }
                self.status = StatusMessage::info("Workspace muted");
                self.save();
            }
            "unmute" => {
                let key = self.cwd.to_string_lossy().into_owned();
                self.muted_workspaces.retain(|entry| entry != &key);
                self.status = StatusMessage::info("Workspace unmuted");
                self.save();
            }
            _ => self.push_system("Usage: /notify on|off|mute|unmute"),
        }
    }

    pub(super) fn cycle_mode(&mut self) {
        self.mode = match self.mode {
            HarnessMode::Plan => HarnessMode::Build,
            HarnessMode::Build => HarnessMode::Full,
            HarnessMode::Full => HarnessMode::Plan,
        };
        self.status = StatusMessage::info(format!("Mode: {}", self.mode.label()));
        self.picker = PickerKind::None;
        self.save();
    }

    /// Set the UI zoom factor (clamped and snapped to the shortcut steps).
    pub fn set_ui_zoom(&mut self, zoom: f32) {
        self.set_zoom(zoom);
    }

    /// Step the UI zoom for the Appearance stepper.
    pub fn step_ui_zoom(&mut self, delta: f32) {
        self.zoom_by(delta);
    }

    /// Reset the UI zoom to 100%.
    pub fn reset_ui_zoom(&mut self) {
        self.set_zoom(1.0);
    }

    pub fn set_theme(&mut self, dark: bool) {
        self.theme_dark = dark;
        self.status = StatusMessage::from(if dark {
            "Theme: dark".to_owned()
        } else {
            "Theme: light".to_owned()
        });
        self.save();
    }

    pub fn toggle_details(&mut self, key: String) {
        if !self.expanded_details.remove(&key) {
            self.expanded_details.insert(key);
        }
    }
}
