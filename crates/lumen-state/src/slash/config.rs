//! Slash commands that read or change settings: model, provider, effort, mode, layout, theme.

use lumen_provider::{Effort, HarnessMode, Permission};

use lumen_core::dock::SplitAxis;
use lumen_core::tabs::TabKind;

use super::words::one_path;
use super::*;
use crate::State;
use crate::approvals::ApprovalMode;
use crate::status::StatusMessage;
use crate::types::PickerKind;
use crate::util::expand_tilde;

impl State {
    pub(super) fn slash_approvals(&mut self, rest: &str) {
        if rest.is_empty() {
            self.slash_permission("");
        } else if let Some(approval) = ApprovalMode::parse(rest) {
            self.old_permission_command(self.models.permission.with_approval(approval));
        } else if rest.trim() == "rules" {
            let rules = lumen_provider::approval_rules::list(&self.host.data_dir, &self.ws.cwd);
            if rules.is_empty() {
                self.push_system(lumen_i18n::tr("chat_agents.approval.no_rules"));
            } else {
                let lines: Vec<String> = rules
                    .iter()
                    .enumerate()
                    .map(|(index, rule)| {
                        let bound = lumen_provider::approval_rules::bound_to(&rule.binding);
                        let line = format!("{}. `{}`", index + 1, rule.command);
                        if bound.is_empty() {
                            line
                        } else {
                            format!("{line} — {bound}")
                        }
                    })
                    .collect();
                self.push_system(format!(
                    "{}\n{}",
                    lumen_i18n::tr("chat_agents.approval.rules"),
                    lines.join("\n")
                ));
            }
        } else if let Some(number) = rest.trim().strip_prefix("forget ") {
            let removed = number.trim().parse::<usize>().ok().is_some_and(|n| {
                n > 0
                    && lumen_provider::approval_rules::forget(
                        &self.host.data_dir,
                        &self.ws.cwd,
                        n - 1,
                    )
            });
            self.status = if removed {
                StatusMessage::success(lumen_i18n::tr("chat_agents.approval.forgot"))
            } else {
                StatusMessage::info(lumen_i18n::tr("chat_agents.approval.no_such_rule"))
            };
        } else {
            self.push_system("Usage: /approvals <rules|forget N>");
        }
    }

    /// `/permission`: say or choose what agents may do without asking.
    pub(super) fn slash_permission(&mut self, rest: &str) {
        if rest.trim().is_empty() {
            let current = self.models.permission;
            self.push_system(format!(
                "{}: {}\n/permission <plan|ask|edit|auto|full>",
                lumen_i18n::tr(current.label_id()),
                lumen_i18n::tr(current.desc_id()),
            ));
        } else if let Some(permission) = Permission::parse(rest) {
            self.select_permission(permission);
        } else {
            self.push_system("Usage: /permission <plan|ask|edit|auto|full>");
        }
    }

    /// A command of the two settings this one replaced: still works, and says what it became.
    fn old_permission_command(&mut self, permission: Permission) {
        self.select_permission(permission);
        self.push_system(lumen_i18n::tr_with(
            "permission.old_command",
            &[("value", &self.models.permission.as_str())],
        ));
    }

    pub(super) fn slash_settings(&mut self, rest: &str) {
        if rest.trim() == "close" {
            self.close_settings();
        } else {
            self.toggle_settings();
        }
    }

    pub(super) fn slash_model(&mut self, rest: &str) {
        if rest.is_empty() {
            self.set_picker(PickerKind::Models);
            return;
        }
        let query = rest.to_lowercase();
        let found = self
            .models
            .providers
            .models()
            .iter()
            .find(|m| {
                m.id.to_lowercase().contains(&query)
                    || m.label.to_lowercase().contains(&query)
                    || format!("{}/{}", m.provider, m.id)
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|m| (m.provider.clone(), m.id.clone()));
        if let Some((provider, model)) = found {
            self.select_model(&provider, &model);
        } else {
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.no_model_matching_use_models",
                &[("rest", &rest)],
            ));
        }
    }

    pub(super) fn slash_provider(&mut self, rest: &str) {
        if rest.is_empty() {
            let mut providers: Vec<String> = self
                .models
                .providers
                .models()
                .iter()
                .map(|m| m.provider.clone())
                .collect();
            providers.sort();
            providers.dedup();
            self.push_system(format!("Providers: {}", providers.join(", ")));
            return;
        }
        let query = rest.to_lowercase();
        let found = self
            .models
            .providers
            .models()
            .iter()
            .find(|m| m.available && m.provider.to_lowercase().contains(&query))
            .map(|m| (m.provider.clone(), m.id.clone()));
        if let Some((provider, model)) = found {
            self.select_model(&provider, &model);
        } else {
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.no_available_provider_matching",
                &[("rest", &rest)],
            ));
        }
    }

    pub(super) fn slash_effort(&mut self, rest: &str) {
        if rest.is_empty() {
            self.push_system(format!(
                "Effort: {} · usage: /effort <minimal|low|medium|high|xhigh|ultra|persistent|max>",
                self.models.effort.label()
            ));
        } else if let Some(effort) = Effort::parse(rest) {
            self.select_effort(effort);
        } else {
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.unknown_effort_valid_minimal_low_medium",
                &[("rest", &rest)],
            ));
        }
    }

    pub(super) fn slash_mode(&mut self, rest: &str) {
        if rest.trim().is_empty() {
            self.slash_permission("");
        } else if let Some(mode) = HarnessMode::parse(rest) {
            self.old_permission_command(self.models.permission.with_mode(mode));
        } else {
            self.slash_permission(rest);
        }
    }

    pub(super) fn slash_theme(&mut self, rest: &str) {
        match rest.trim() {
            "dark" | "on" => self.set_theme(true),
            "light" | "off" => self.set_theme(false),
            "" => {
                let next = !self.app.theme_dark;
                self.set_theme(next);
            }
            _ => {
                self.status =
                    StatusMessage::info(lumen_i18n::tr("state.msg.usage_theme_dark_light"))
            }
        }
    }

    pub(super) fn slash_split(&mut self, rest: &str) {
        match rest.trim() {
            "on" => {
                if !self.dock().is_split() {
                    self.toggle_split_terminal();
                }
            }
            "off" => {
                if self.dock().is_split() {
                    self.close_split_dock();
                }
            }
            "vertical" | "v" => self.open_tab_in_split(TabKind::Terminal, SplitAxis::Vertical),
            "horizontal" | "h" => self.open_tab_in_split(TabKind::Terminal, SplitAxis::Horizontal),
            "axis" | "toggle" => self.toggle_split_axis(),
            "" => self.toggle_split_terminal(),
            _ => {
                self.status = StatusMessage::info(lumen_i18n::tr(
                    "state.msg.usage_split_on_off_vertical_horizontal_axis",
                ))
            }
        }
    }

    pub(super) fn slash_layout(&mut self, rest: &str) {
        match rest.trim() {
            "reset" | "" => self.reset_layout(),
            _ => self.status = StatusMessage::info(lumen_i18n::tr("state.msg.usage_layout_reset")),
        }
    }

    pub(super) fn slash_vim(&mut self, rest: &str) {
        match parse_toggle(rest, self.code.vim_mode) {
            Some(on) => self.set_vim_mode(on),
            None => self.status = StatusMessage::info(lumen_i18n::tr("state.msg.usage_vim_on_off")),
        }
    }

    pub(super) fn slash_format_on_save(&mut self, rest: &str) {
        match parse_toggle(rest, self.code.format_on_save) {
            Some(on) => self.set_format_on_save(on),
            None => {
                self.status =
                    StatusMessage::info(lumen_i18n::tr("state.msg.usage_format_on_save_on_off"))
            }
        }
    }

    pub(super) fn slash_cwd(&mut self, rest: &str) {
        if rest.is_empty() {
            self.push_system(format!("Workspace: {}", self.cwd_display()));
            return;
        }
        let path = match one_path(rest, "/cwd <path>") {
            Ok(path) => expand_tilde(&path),
            Err(message) => {
                self.push_system(message);
                return;
            }
        };
        if path.is_dir() {
            self.set_workspace(&path);
        } else {
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.not_a_directory",
                &[("path", &path.display())],
            ));
        }
    }
}
