//! Command palette, quick-open picker and jump picker.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_provider::{Effort, HarnessMode};

use lumen_core::dock::{PRIMARY_GROUP, SplitAxis};
use lumen_core::jobs::{Job, JobPoll};
use lumen_core::tabs::TabKind;

use crate::State;
use crate::files::is_ignored_entry;
use crate::status::StatusKind;
use crate::status::StatusMessage;
use crate::types::{CenterTab, FocusArea, PickerKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteCommand {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

pub(super) const PALETTE_COMMANDS: &[PaletteCommand] = &[
    PaletteCommand {
        id: "new_session",
        label: crate::model::NEW_SESSION_TITLE,
        shortcut: "⌘N",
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
        id: "tour",
        label: "Show product tour",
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
        id: "feature_wall",
        label: "Explore Lumen features",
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
];

/// Deepest subfolder scanned from the workspace root for quick-open suggestions.
const QUICK_SCAN_DEPTH: usize = 5;
/// Most sessions listed in the command palette session jump list.
/// Most files collected from a directory before sorting for quick-open suggestions.
const QUICK_SCAN_RESULTS: usize = 50;

/// Quick Open index build; `refresh` rebuilds an index that is already in use.
pub(super) struct QuickJob {
    pub(super) job: Job<lumen_workspace::quick::QuickIndex>,
    pub(super) root: PathBuf,
    pub(super) refresh: bool,
}

pub(crate) fn quick_scan(
    root: &Path,
    dir: &Path,
    query: &str,
    depth: usize,
    out: &mut Vec<String>,
) {
    if depth > QUICK_SCAN_DEPTH || out.len() >= QUICK_SCAN_RESULTS {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= QUICK_SCAN_RESULTS {
            break;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_ignored_entry(name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| path.to_string_lossy().into_owned());
        if meta.is_dir() {
            if relative.to_lowercase().contains(query) {
                out.push(format!("{relative}/"));
            }
            quick_scan(root, &path, query, depth + 1, out);
        } else if meta.is_file() && relative.to_lowercase().contains(query) {
            out.push(relative);
        }
    }
}

impl State {
    pub(crate) fn start_quick_job(&mut self, root: &Path, refresh: bool) {
        if self
            .quick_job
            .as_ref()
            .is_some_and(|job| job.root == root && job.refresh == refresh)
        {
            self.status = StatusMessage::indexing();
            return;
        }
        let worker_root = root.to_path_buf();
        let runner = self.index_runner;
        self.status = StatusMessage::indexing();
        self.quick_job = Some(QuickJob {
            job: Job::spawn(move || runner(&worker_root)),
            root: root.to_path_buf(),
            refresh,
        });
    }

    /// True while the Quick Open index is being built. Lets the picker show an indexing
    /// state instead of "no files" (the view is not wired to it yet).
    pub fn quick_indexing(&self) -> bool {
        self.quick_job.is_some()
    }

    pub(super) fn poll_quick_job(&mut self) -> bool {
        let Some(pending) = self.quick_job.as_ref() else {
            return false;
        };
        let index = match pending.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(index) => Some(index),
            JobPoll::Lost => None,
        };
        let Some(done) = self.quick_job.take() else {
            return false;
        };
        let current_root = fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        let indexing = self.status.kind() == StatusKind::Indexing;
        if current_root != done.root {
            // The workspace changed while indexing: the result describes another tree.
            return true;
        }
        match index {
            Some(index) => {
                if indexing {
                    self.status = StatusMessage::ready();
                }
                self.quick_index = index;
                self.quick_root = Some(done.root);
            }
            None => {
                self.quick_root = Some(done.root);
                if indexing {
                    self.status =
                        StatusMessage::error(crate::i18n::tr("state.msg.indexing_failed"));
                }
            }
        }
        if self.picker == PickerKind::Quick {
            self.refresh_picker_results();
        }
        true
    }

    pub(super) fn open_quick_picker(&mut self) {
        self.open_quick_picker_query("");
    }

    pub(crate) fn open_quick_picker_query(&mut self, query: &str) {
        self.remember_picker_invoker();
        if self.center_tab() != CenterTab::Chat {
            self.select_center_chat();
        }
        self.picker = PickerKind::Quick;
        self.fields.picker.set_preedit("");
        self.picker_query = lumen_core::textutil::head(query.trim(), 80).to_owned();
        self.picker_index = 0;
        self.searching = false;
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.focused_seam = None;
        self.quick_refresh_attempted = false;
        self.refresh_picker_results();
    }

    pub(crate) fn open_jump_picker(&mut self) {
        self.remember_picker_invoker();
        if self.center_tab() != CenterTab::Chat {
            self.select_center_chat();
        }
        self.picker = PickerKind::Jump;
        self.fields.picker.set_preedit("");
        self.picker_query.clear();
        self.picker_index = 0;
        self.jump_filter = crate::palette_sources::JumpFilter::All;
        self.jump_filter_open = false;
        self.searching = false;
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.focused_seam = None;
        self.quick_refresh_attempted = false;
        self.refresh_picker_results();
    }

    pub(super) fn refresh_picker_results(&mut self) {
        match self.picker {
            PickerKind::Quick => {
                let root = fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
                if self.quick_root.as_deref() != Some(root.as_path()) {
                    // Index this workspace off the UI thread; results arrive from `tick`.
                    self.quick_results.clear();
                    self.picker_index = 0;
                    self.quick_refresh_attempted = false;
                    self.start_quick_job(&root, false);
                    return;
                }
                let results = lumen_workspace::quick::rank(
                    &self.quick_index,
                    &self.picker_query,
                    &self.recent_files,
                    24,
                );
                let path_query = lumen_workspace::quick::parse_location(&self.picker_query).query;
                if results.is_empty()
                    && !path_query.trim().is_empty()
                    && !self.quick_refresh_attempted
                {
                    // Files may have appeared since the index was built: rebuild once.
                    self.quick_refresh_attempted = true;
                    self.start_quick_job(&root, true);
                }
                self.quick_results = results;
                if self.picker_index >= self.quick_results.len() {
                    self.picker_index = self.quick_results.len().saturating_sub(1);
                }
            }
            PickerKind::Jump => {
                let query = self.picker_query.clone();
                self.jump_results = self.build_jump_entries(&query);
                if self.picker_index >= self.jump_results.len() {
                    self.picker_index = self.jump_results.len().saturating_sub(1);
                }
            }
            _ => {}
        }
    }

    pub fn set_picker(&mut self, picker: PickerKind) {
        if picker == PickerKind::Quick {
            self.open_quick_picker();
            return;
        }
        if picker == PickerKind::Jump {
            self.open_jump_picker();
            return;
        }
        self.fields.picker.set_preedit("");
        if self.picker == picker {
            self.picker = PickerKind::None;
            self.picker_query.clear();
        } else {
            self.remember_picker_invoker();
            self.picker = picker;
            self.picker_query.clear();
            self.chat_extras.provider_filter = None;
            self.picker_index = self.current_value_index(picker);
            if picker != PickerKind::None {
                // The worker sheet covers the chat column (and the picker with it): close it.
                if self.worker_sheet.is_some() {
                    self.close_worker_sheet();
                }
                if self.center_tab() != CenterTab::Chat {
                    self.select_center_chat();
                }
                self.searching = false;
                self.set_focus(FocusArea::Chat);
                self.set_focused_group(PRIMARY_GROUP);
                self.focused_seam = None;
            }
        }
    }

    /// Row of the checked value in a selection picker, so the keyboard highlight starts there
    /// instead of showing a second highlighted row.
    fn current_value_index(&self, picker: PickerKind) -> usize {
        match picker {
            PickerKind::Models => self
                .filtered_models()
                .iter()
                .position(|m| m.provider == self.provider && m.id == self.model),
            PickerKind::Modes => Some(match self.mode {
                HarnessMode::Plan => 0,
                HarnessMode::Build => 1,
                HarnessMode::Full => 2,
            }),
            PickerKind::Efforts => self
                .selected_model()
                .and_then(|m| m.efforts.iter().position(|effort| *effort == self.effort)),
            _ => None,
        }
        .unwrap_or(0)
    }

    pub fn filtered_palette_commands(&self) -> Vec<PaletteCommand> {
        let query = self.picker_query.trim().to_lowercase();
        PALETTE_COMMANDS
            .iter()
            .copied()
            .chain(self.plugin_palette_commands())
            .filter(|command| {
                if query.is_empty() {
                    return true;
                }
                let haystack = format!("{} {}", command.label, command.id).to_lowercase();
                query.split_whitespace().all(|term| haystack.contains(term))
            })
            .collect()
    }

    pub fn execute_palette_command(&mut self, id: &str) {
        self.picker = PickerKind::None;
        self.picker_query.clear();
        self.picker_index = 0;
        match id {
            "new_session" => self.new_session(),
            "window_new" => self.new_window(),
            "window_move_workspace" => self.move_workspace_to_new_window(),
            "search_sessions" => self.start_search(),
            "models" => self.set_picker(PickerKind::Models),
            "efforts" => self.set_picker(PickerKind::Efforts),
            "cycle_mode" => self.cycle_mode(),
            "clear_session" => self.clear_current(),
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
                let next = !self.theme_dark;
                self.set_theme(next);
            }
            "edit_file" => self.enter_edit_mode(),
            "format" => self.format_editor_buffer(),
            "vim_mode" => {
                let next = !self.vim_mode;
                self.set_vim_mode(next);
            }
            "format_on_save" => {
                let next = !self.format_on_save;
                self.set_format_on_save(next);
            }
            "notifications" => {
                let next = !self.notifications;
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
            "tour" => self.open_tour(),
            "stats" => self.open_page(crate::PageKind::Stats),
            "history" => self.open_page(crate::PageKind::History),
            "artifacts" => self.open_page(crate::PageKind::Artifacts),
            "skills" => self.open_page(crate::PageKind::Skills),
            "automations" => self.open_page(crate::PageKind::Automations),
            "dashboard" => self.open_page(crate::PageKind::Dashboard),
            "orchestration" => self.open_page(crate::PageKind::Orchestration),
            "account_profile" => self.accounts_cycle_profile(),
            "about" => self.open_about_dialog(),
            "check_updates" => {
                self.show_settings_pane(crate::SettingsPane::About);
                self.check_for_updates();
            }
            "shortcuts_sheet" => self.open_shortcuts_sheet(),
            "whats_new" => self.open_whats_new(),
            "update_details" => self.open_update_dialog(),
            "trust_workspace" => self.open_trust_workspace_dialog(),
            "export_session" => self.open_export_dialog(),
            "notification_setup" => self.open_notification_setup(),
            "feature_wall" => self.open_feature_wall(),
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
                let path = self.cwd.display().to_string();
                self.open_confirm_rename_workspace(&path);
            }
            "remove_workspace" => {
                let path = self.cwd.display().to_string();
                self.open_confirm_delete_workspace(&path);
            }
            other if other.starts_with(crate::plugin_host::PALETTE_PREFIX) => {
                self.run_plugin_palette(other)
            }
            _ => {}
        }
    }

    pub fn picker_count(&self) -> usize {
        match self.picker {
            PickerKind::Models => self.filtered_models().len(),
            PickerKind::Modes => 3,
            PickerKind::Efforts => self
                .selected_model()
                .map(|m| m.efforts.len())
                .unwrap_or(Effort::ALL.len()),
            PickerKind::Commands => self.filtered_palette_commands().len(),
            PickerKind::Quick => self.quick_results.len(),
            PickerKind::Jump => self.jump_results.len(),
            PickerKind::Context => self.context_panel_rows().len(),
            PickerKind::None => 0,
        }
    }

    /// Click on picker row `index`: highlight it and run it.
    pub fn picker_pick(&mut self, index: usize) {
        self.picker_index = index;
        self.picker_activate();
    }

    pub(crate) fn picker_activate(&mut self) {
        let index = self.picker_index;
        match self.picker {
            PickerKind::Models => {
                if let Some(model) = self.filtered_models().get(index).cloned() {
                    self.select_model(&model.provider, &model.id);
                }
            }
            PickerKind::Modes => {
                let mode = match index {
                    0 => HarnessMode::Plan,
                    1 => HarnessMode::Build,
                    _ => HarnessMode::Full,
                };
                self.select_mode(mode);
            }
            PickerKind::Efforts => {
                let efforts = self
                    .selected_model()
                    .map(|m| m.efforts.clone())
                    .unwrap_or_else(|| Effort::ALL.to_vec());
                if let Some(effort) = efforts.get(index).copied() {
                    self.select_effort(effort);
                }
            }
            PickerKind::Commands => {
                let commands = self.filtered_palette_commands();
                if let Some(command) = commands.get(index).copied() {
                    // A command that opens another picker (Models, Quick Open) returns to the
                    // same invoker as the palette.
                    let invoker = self.menu.picker_return.take();
                    self.execute_palette_command(command.id);
                    if self.picker != PickerKind::None && invoker.is_some() {
                        self.menu.picker_return = invoker;
                    }
                }
            }
            PickerKind::Quick => {
                if let Some(path) = self.quick_results.get(index).cloned() {
                    let location = lumen_workspace::quick::parse_location(&self.picker_query);
                    let target = match (location.line, location.column) {
                        (Some(line), Some(column)) => format!("{path}:{line}:{column}"),
                        (Some(line), None) => format!("{path}:{line}"),
                        (None, _) => path,
                    };
                    self.picker = PickerKind::None;
                    self.picker_query.clear();
                    self.open_file(&target);
                }
            }
            PickerKind::Context => {
                self.picker = PickerKind::None;
                self.picker_query.clear();
            }
            PickerKind::Jump => {
                if let Some(entry) = self.jump_results.get(index).cloned() {
                    self.picker = PickerKind::None;
                    self.picker_query.clear();
                    self.activate_jump_target(entry.target);
                }
            }
            PickerKind::None => {}
        }
    }

    pub(super) fn handle_quick_open(&mut self, rest: &str) {
        let raw = rest.trim();
        if raw.is_empty() {
            self.open_quick_picker();
            return;
        }
        let query = raw.to_lowercase();
        let root = fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        let mut matches = Vec::new();
        quick_scan(&root, &root, &query, 0, &mut matches);
        if matches.is_empty() {
            self.push_system(format!("No files matching '{rest}'"));
        } else {
            matches.truncate(25);
            self.push_system(format!("Matches:\n{}", matches.join("\n")));
        }
    }
}
