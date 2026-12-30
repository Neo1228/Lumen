//! The command table and running a command.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteCommand {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

/// Command ids of `SETTINGS_ALIASES`, in the same order.
pub(super) const ALIAS_COMMANDS: [&str; SETTINGS_ALIASES.len()] = [
    "settings.alias.tasks",
    "settings.alias.account",
    "settings.alias.skills",
    "settings.alias.artifacts",
    "settings.alias.automations",
    "settings.alias.computer-use",
    "settings.alias.quick-commands",
    "settings.alias.experimental",
];

pub(super) fn alias_command(
    id: &str,
) -> Option<&'static (&'static str, &'static str, SettingsPane, &'static str)> {
    let at = ALIAS_COMMANDS.iter().position(|command| *command == id)?;
    SETTINGS_ALIASES.get(at)
}

pub(in super::super) const PALETTE_COMMANDS: &[PaletteCommand] = &[
    PaletteCommand {
        id: "new_session",
        label: crate::model::NEW_SESSION_TITLE,
        shortcut: "⌘N",
    },
    PaletteCommand {
        id: "approve_pending",
        label: "Approve pending tool call",
        shortcut: "",
    },
    PaletteCommand {
        id: "next_waiting",
        label: "Go to next agent that needs you",
        shortcut: "",
    },
    PaletteCommand {
        id: "deny_pending",
        label: "Deny pending tool call",
        shortcut: "",
    },
    PaletteCommand {
        id: "window_new",
        label: "Window: New window",
        shortcut: "⌘⇧N",
    },
    PaletteCommand {
        id: "window_move_workspace",
        label: "Window: Move workspace to new window",
        shortcut: "",
    },
    PaletteCommand {
        id: "search_sessions",
        label: "Search sessions",
        shortcut: "",
    },
    PaletteCommand {
        id: "models",
        label: "Open model picker",
        shortcut: "",
    },
    PaletteCommand {
        id: "efforts",
        label: "Open reasoning effort picker",
        shortcut: "",
    },
    PaletteCommand {
        id: "cycle_mode",
        label: "Cycle harness mode",
        shortcut: "",
    },
    PaletteCommand {
        id: "clear_session",
        label: "Clear current session",
        shortcut: "",
    },
    PaletteCommand {
        id: "stop",
        label: "Stop generation",
        shortcut: "Esc",
    },
    PaletteCommand {
        id: "export",
        label: "Export transcript",
        shortcut: "",
    },
    PaletteCommand {
        id: "focus_composer",
        label: "Focus composer",
        shortcut: "Esc",
    },
    PaletteCommand {
        id: "help",
        label: "Help / commands",
        shortcut: "",
    },
    PaletteCommand {
        id: "files",
        label: "Open workspace files",
        shortcut: "",
    },
    PaletteCommand {
        id: "close_viewer",
        label: "Close file viewer",
        shortcut: "Esc",
    },
    PaletteCommand {
        id: "toggle_inspector",
        label: "Toggle inspector",
        shortcut: "⌘I",
    },
    PaletteCommand {
        id: "spawn",
        label: "Spawn agent prompt",
        shortcut: "",
    },
    PaletteCommand {
        id: "toggle_sidebar",
        label: "Toggle sidebar",
        shortcut: "⌘B",
    },
    PaletteCommand {
        id: "toggle_terminal",
        label: "Toggle terminal",
        shortcut: "",
    },
    PaletteCommand {
        id: "split_terminal",
        label: "Split with terminal",
        shortcut: "",
    },
    PaletteCommand {
        id: "split_vertical",
        label: "Split terminal vertically",
        shortcut: "",
    },
    PaletteCommand {
        id: "close_split",
        label: "Close split pane",
        shortcut: "",
    },
    PaletteCommand {
        id: "settings",
        label: "Open settings",
        shortcut: "",
    },
    PaletteCommand {
        id: "theme",
        label: "Toggle dark / light theme",
        shortcut: "",
    },
    PaletteCommand {
        id: "edit_file",
        label: "Edit current file",
        shortcut: "",
    },
    PaletteCommand {
        id: "format",
        label: "Format current editor buffer",
        shortcut: "",
    },
    PaletteCommand {
        id: "vim_mode",
        label: "Toggle Vim mode",
        shortcut: "",
    },
    PaletteCommand {
        id: "format_on_save",
        label: "Toggle format on save",
        shortcut: "",
    },
    PaletteCommand {
        id: "notifications",
        label: "Toggle desktop notifications",
        shortcut: "",
    },
    PaletteCommand {
        id: "keepawake",
        label: "Cycle keep-awake mode",
        shortcut: "",
    },
    PaletteCommand {
        id: "lsp_status",
        label: "LSP status",
        shortcut: "",
    },
    PaletteCommand {
        id: "lsp_diagnostics",
        label: "Show LSP diagnostics",
        shortcut: "",
    },
    PaletteCommand {
        id: "diagnostics",
        label: "Run workspace diagnostics",
        shortcut: "",
    },
    PaletteCommand {
        id: "fork",
        label: "Fork session",
        shortcut: "",
    },
    PaletteCommand {
        id: "quick_open",
        label: "Quick open file",
        shortcut: "⌘P",
    },
    PaletteCommand {
        id: "jump",
        label: "Jump to session or workspace",
        shortcut: "⌘J",
    },
    PaletteCommand {
        id: "git_diff",
        label: "Show git diff",
        shortcut: "",
    },
    PaletteCommand {
        id: "source_control",
        label: "Show Source Control",
        shortcut: "⌘⇧G",
    },
    PaletteCommand {
        id: "git_sync",
        label: "Git: Sync (pull and push)",
        shortcut: "",
    },
    PaletteCommand {
        id: "git_fetch",
        label: "Git: Fetch",
        shortcut: "",
    },
    PaletteCommand {
        id: "status",
        label: "Show workspace status",
        shortcut: "",
    },
    PaletteCommand {
        id: "new_workspace",
        label: "New workspace",
        shortcut: "",
    },
    PaletteCommand {
        id: "cleanup_workspaces",
        label: "Clean up workspaces",
        shortcut: "",
    },
    PaletteCommand {
        id: "quick_commands",
        label: "Quick commands",
        shortcut: "",
    },
    PaletteCommand {
        id: "ports",
        label: "Show listening ports",
        shortcut: "",
    },
    PaletteCommand {
        id: "agents",
        label: "Launch agent",
        shortcut: "",
    },
    PaletteCommand {
        id: "notes_new",
        label: "New markdown note",
        shortcut: "",
    },
    PaletteCommand {
        id: "notes_open",
        label: "Open notes",
        shortcut: "",
    },
    PaletteCommand {
        id: "notes_split",
        label: "Toggle notes preview split",
        shortcut: "",
    },
    PaletteCommand {
        id: "onboarding",
        label: "Show onboarding",
        shortcut: "",
    },
    PaletteCommand {
        id: "stats",
        label: "Open usage & cost",
        shortcut: "",
    },
    PaletteCommand {
        id: "history",
        label: "Open session history",
        shortcut: "",
    },
    PaletteCommand {
        id: "artifacts",
        label: "Open artifacts",
        shortcut: "",
    },
    PaletteCommand {
        id: "skills",
        label: "Open skills & commands",
        shortcut: "",
    },
    PaletteCommand {
        id: "automations",
        label: "Open automations",
        shortcut: "",
    },
    PaletteCommand {
        id: "dashboard",
        label: "Open agent dashboard",
        shortcut: "",
    },
    PaletteCommand {
        id: "orchestration",
        label: "Open orchestration",
        shortcut: "",
    },
    PaletteCommand {
        id: "orchestration_start",
        label: "Start an orchestration run",
        shortcut: "",
    },
    PaletteCommand {
        id: "mobile",
        label: "Open Mobile",
        shortcut: "",
    },
    PaletteCommand {
        id: "account_profile",
        label: "Switch account profile",
        shortcut: "",
    },
    PaletteCommand {
        id: "about",
        label: "About Lumen",
        shortcut: "",
    },
    PaletteCommand {
        id: "check_updates",
        label: "Check for updates",
        shortcut: "",
    },
    PaletteCommand {
        id: "shortcuts_sheet",
        label: "Keyboard shortcuts",
        shortcut: "⌘/",
    },
    PaletteCommand {
        id: "whats_new",
        label: "What's new in Lumen",
        shortcut: "",
    },
    PaletteCommand {
        id: "update_details",
        label: "Show update details",
        shortcut: "",
    },
    PaletteCommand {
        id: "trust_workspace",
        label: "Review workspace trust",
        shortcut: "",
    },
    PaletteCommand {
        id: "jump_to_prompt",
        label: "Jump to a prompt…",
        shortcut: "",
    },
    PaletteCommand {
        id: "export_session",
        label: "Export session…",
        shortcut: "",
    },
    PaletteCommand {
        id: "notification_setup",
        label: "Notification setup",
        shortcut: "",
    },
    PaletteCommand {
        id: "discard_changes",
        label: "Discard unsaved changes…",
        shortcut: "",
    },
    PaletteCommand {
        id: "rename_session",
        label: "Rename current session…",
        shortcut: "",
    },
    PaletteCommand {
        id: "delete_session",
        label: "Delete current session…",
        shortcut: "",
    },
    PaletteCommand {
        id: "rename_workspace",
        label: "Rename current workspace…",
        shortcut: "",
    },
    PaletteCommand {
        id: "remove_workspace",
        label: "Remove current workspace…",
        shortcut: "",
    },
    PaletteCommand {
        id: "context_panel",
        label: "Open context panel",
        shortcut: "",
    },
    PaletteCommand {
        id: "copy_workspace_path",
        label: "Copy workspace path",
        shortcut: "",
    },
    PaletteCommand {
        id: "open_terminal",
        label: "Open terminal",
        shortcut: "",
    },
];

/// Commands that change state in place without opening a different surface, so the palette
/// hands keyboard focus back to the terminal/editor/inspector it was invoked from.
pub(super) fn palette_restores_focus(id: &str) -> bool {
    matches!(
        id,
        "toggle_sidebar"
            | "toggle_inspector"
            | "toggle_terminal"
            | "split_terminal"
            | "split_vertical"
            | "close_split"
            | "theme"
            | "vim_mode"
            | "format_on_save"
            | "notifications"
            | "keepawake"
            | "format"
            | "close_viewer"
            | "cycle_mode"
            | "stop"
            | "clear_session"
            | "git_fetch"
            | "git_sync"
            | "git_diff"
            | "source_control"
            | "lsp_status"
            | "lsp_diagnostics"
            | "diagnostics"
    )
}

impl State {
    /// Row of the checked value in a selection picker, so the keyboard highlight starts there
    /// instead of showing a second highlighted row.
    pub(super) fn current_value_index(&self, picker: PickerKind) -> usize {
        match picker {
            PickerKind::Models => self
                .filtered_models()
                .iter()
                .position(|m| m.provider == self.models.provider && m.id == self.models.model),
            PickerKind::Modes => Some(match self.models.mode {
                HarnessMode::Plan => 0,
                HarnessMode::Build => 1,
                HarnessMode::AcceptEdits => 2,
                HarnessMode::Full => 3,
            }),
            PickerKind::Efforts => self.selected_model().and_then(|m| {
                m.efforts
                    .iter()
                    .position(|effort| *effort == self.models.effort)
            }),
            _ => None,
        }
        .unwrap_or(0)
    }

    /// Localized title of one palette command (catalog source lookup for static labels).
    pub fn palette_command_label(&self, command: &PaletteCommand) -> String {
        let pane_title = command
            .id
            .strip_prefix("settings.pane.")
            .and_then(|slug| SettingsPane::ALL.into_iter().find(|p| p.slug() == slug))
            .map(SettingsPane::title)
            .or_else(|| alias_command(command.id).map(|&(_, title, _, _)| title));
        if let Some(title) = pane_title {
            return lumen_i18n::text_args(
                self.lang(),
                "fixup.palette.settings_pane",
                &[(
                    "pane",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&lumen_i18n::tr_source(title))),
                )],
            );
        }
        lumen_i18n::id_for_source(command.label).map_or_else(
            || command.label.to_owned(),
            |id| lumen_i18n::text(self.lang(), id),
        )
    }

    /// Why a palette command cannot run right now, or `None` when it can.
    pub fn palette_command_disabled_reason(&self, command: PaletteCommand) -> Option<String> {
        if !self.ws.cwd.as_os_str().is_empty() && !self.ws.cwd.is_dir() {
            return Some(lumen_i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_workspace",
            ));
        }
        let no_editor = self.code.editor.is_none();
        let no_file = self.code.editor.is_none() && self.preview.viewer.is_none();
        let no_session = self.active_session().is_none();
        match command.id {
            "format" if no_editor => Some(lumen_i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_editor",
            )),
            "edit_file" if no_file => Some(lumen_i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_file",
            )),
            "close_viewer" if no_file => Some(lumen_i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_file",
            )),
            "export" | "rename_session" | "delete_session" if no_session => Some(lumen_i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_session",
            )),
            "editor.save" if no_editor => Some(lumen_i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_editor",
            )),
            "editor.save" if self.code.editor.as_ref().is_some_and(|e| !e.dirty) => Some(
                lumen_i18n::text(self.lang(), "fixup.palette.disabled.no_changes"),
            ),
            "remove_workspace" | "rename_workspace" if !self.ws.workspace_attached => Some(
                lumen_i18n::text(self.lang(), "fixup.palette.disabled.no_workspace"),
            ),
            _ => None,
        }
    }

    /// Static commands plus keymap actions, settings panes, and plugin commands, fuzzy-ranked.
    #[allow(
        clippy::too_many_lines,
        reason = "one ranked index over static, pane, keymap and plugin commands"
    )]
    pub fn filtered_palette_commands(&self) -> Vec<PaletteCommand> {
        let mut all: Vec<PaletteCommand> = PALETTE_COMMANDS.to_vec();
        for pane in SettingsPane::ALL {
            all.push(PaletteCommand {
                id: pane.command_id(),
                label: pane.title(),
                shortcut: "",
            });
        }
        // Panes that merged into another are still found by their old names.
        for (&id, &(_, title, _, _)) in ALIAS_COMMANDS.iter().zip(SETTINGS_ALIASES) {
            all.push(PaletteCommand {
                id,
                label: title,
                shortcut: "",
            });
        }
        for def in ACTIONS.iter() {
            if !def.palette.is_empty()
                || def.id == lumen_keymap::table::HOLD_ACTION
                || all.iter().any(|command| command.id == def.id)
            {
                continue;
            }
            all.push(PaletteCommand {
                id: def.id,
                label: def.title,
                shortcut: "",
            });
        }
        all.extend(self.plugin_palette_commands());
        let query = self.palette.picker_query.trim().to_lowercase();
        let recent = |id: &str| {
            self.palette
                .palette_recent
                .iter()
                .position(|entry| entry == id)
                .unwrap_or(usize::MAX)
        };
        if query.is_empty() {
            all.sort_by_key(|command| recent(command.id));
            return all;
        }
        let terms: Vec<&str> = query.split_whitespace().collect();
        let mut scored: Vec<(i32, usize, usize, PaletteCommand)> = all
            .into_iter()
            .filter_map(|command| {
                let label = self.palette_command_label(&command);
                let haystack = format!("{} {} {}", command.label, label, command.id);
                let mut score = 0i32;
                for term in &terms {
                    let hit = lumen_workspace::quick::fuzzy_score(&haystack, term)?;
                    score = score.saturating_add(hit);
                }
                Some((score, recent(command.id), 0, command))
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then(a.1.cmp(&b.1))
                .then(a.3.label.cmp(b.3.label))
        });
        scored
            .into_iter()
            .map(|(_, _, _, command)| command)
            .collect()
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one exhaustive command router plus focus/dynamic dispatch"
    )]
    pub fn execute_palette_command(&mut self, id: &str) {
        let invoker = self.frame.menu.picker_return.take();
        if !id.is_empty() {
            self.palette.palette_recent.retain(|entry| entry != id);
            self.palette.palette_recent.insert(0, id.to_owned());
            self.palette.palette_recent.truncate(20);
        }
        self.palette.close();
        self.palette.picker_index = 0;
        match id {
            "next_waiting" => self.next_waiting_agent(),
            "approve_pending" => self.decide_pending_approval(true),
            "deny_pending" => self.decide_pending_approval(false),
            "new_session" => self.new_session(),
            "window_new" => self.new_window(),
            "window_move_workspace" => self.move_workspace_to_new_window(),
            "search_sessions" => self.start_search(),
            "models" => self.set_picker(PickerKind::Models),
            "efforts" => self.set_picker(PickerKind::Efforts),
            "cycle_mode" => self.cycle_mode(),
            "clear_session" => self.clear_unless_running(),
            "stop" => self.stop(),
            "export" => self.export_current(),
            "focus_composer" => self.focus_composer(),
            "help" => self.show_help(),
            "files" => self.show_files(),
            "close_viewer" => self.close_viewer(),
            "toggle_inspector" => self.toggle_inspector(),
            "spawn" => self.start_spawn_prompt(),
            "toggle_sidebar" => self.toggle_sidebar(),
            "toggle_terminal" => self.toggle_terminal(),
            "split_terminal" => self.toggle_split_terminal(),
            "split_vertical" => self.open_tab_in_split(TabKind::Terminal, SplitAxis::Vertical),
            "close_split" => self.close_split_dock(),
            "settings" => self.show_settings(),
            "theme" => {
                let next = !self.app.theme_dark;
                self.set_theme(next);
            }
            "edit_file" => self.enter_edit_mode(),
            "format" => self.format_editor_buffer(),
            "vim_mode" => {
                let next = !self.code.vim_mode;
                self.set_vim_mode(next);
            }
            "format_on_save" => {
                let next = !self.code.format_on_save;
                self.set_format_on_save(next);
            }
            "notifications" => {
                let next = !self.attention.notifications;
                self.set_notifications(next);
            }
            "keepawake" => self.toggle_keepawake(),
            "lsp_status" => self.handle_lsp_command("status"),
            "lsp_diagnostics" => self.handle_lsp_command("diagnostics"),
            "diagnostics" => self.run_diagnostics(true),
            "fork" => {
                let _ = self.fork_session(None);
            }
            "quick_open" => self.open_quick_picker(),
            "jump" => self.open_jump_picker(),
            "git_diff" => self.handle_command("/diff"),
            "source_control" => self.toggle_source_control(),
            "git_sync" => self.handle_git_command("sync"),
            "git_fetch" => self.handle_git_command("fetch"),
            "status" => self.handle_command("/status"),
            "new_workspace" => self.open_new_workspace(),
            "cleanup_workspaces" => self.open_cleanup(),
            "quick_commands" => self.open_quick_menu(),
            "ports" => self.toggle_ports_panel(),
            "agents" => self.open_agent_catalog(),
            "notes_new" => {
                self.new_note();
            }
            "notes_open" => self.show_notes(),
            "notes_split" => self.toggle_notes_split(),
            "onboarding" => self.open_onboarding(),
            "stats" => self.open_page(crate::PageKind::Stats),
            "history" => self.open_page(crate::PageKind::History),
            "artifacts" => self.open_page(crate::PageKind::Artifacts),
            "skills" => self.open_page(crate::PageKind::Skills),
            "automations" => self.open_page(crate::PageKind::Automations),
            "dashboard" => self.open_page(crate::PageKind::Dashboard),
            "orchestration" => self.open_page(crate::PageKind::Orchestration),
            "orchestration_start" => self.orchestration_open_start(),
            "mobile" => self.open_mobile_page(),
            "account_profile" => self.accounts_cycle_profile(),
            "about" => self.open_about_dialog(),
            "check_updates" => {
                self.show_settings_pane(SettingsPane::About);
                self.check_for_updates();
            }
            "shortcuts_sheet" => self.open_shortcuts_sheet(),
            "whats_new" => self.open_whats_new(),
            "update_details" => self.open_update_dialog(),
            "trust_workspace" => self.open_trust_workspace_dialog(),
            "jump_to_prompt" => self.open_prompt_outline(),
            "export_session" => self.open_export_dialog(),
            "notification_setup" => self.open_notification_setup(),
            "discard_changes" => self.open_confirm_discard_changes(),
            "rename_session" => {
                let index = self.active_index();
                self.open_confirm_rename_session(index);
            }
            "delete_session" => {
                let index = self.active_index();
                self.open_confirm_delete_session(index);
            }
            "rename_workspace" => {
                let path = self.ws.cwd.display().to_string();
                self.open_confirm_rename_workspace(&path);
            }
            "remove_workspace" => {
                let path = self.ws.cwd.display().to_string();
                self.open_confirm_delete_workspace(&path);
            }
            "context_panel" => self.open_context_panel(),
            "copy_workspace_path" => {
                let path = self.ws.cwd.display().to_string();
                self.copy_text(&path, "workspace path");
            }
            "open_terminal" => self.open_terminal(),
            other if other.starts_with(crate::plugin_host::PALETTE_PREFIX) => {
                self.run_plugin_palette(other)
            }
            _ => {}
        }
        if let Some(slug) = id.strip_prefix("settings.pane.")
            && let Some(pane) = SettingsPane::ALL
                .iter()
                .copied()
                .find(|pane| pane.slug() == slug)
        {
            self.show_settings_pane(pane);
        } else if let Some(&(_, _, pane, anchor)) = alias_command(id) {
            self.show_settings_anchor(pane, anchor);
        } else if ACTIONS
            .iter()
            .any(|def| def.id == id && def.palette.is_empty())
        {
            self.run_keymap_action_id(id);
        }
        if self.palette.picker == PickerKind::None
            && palette_restores_focus(id)
            && let Some(snapshot) = invoker
        {
            self.restore_focus(snapshot);
        }
    }
}
