//! Command palette, quick-open picker and jump picker.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_provider::{Effort, HarnessMode};

use lumen_core::dock::{PRIMARY_GROUP, SplitAxis};
use lumen_core::jobs::{Job, JobPoll};
use lumen_core::tabs::TabKind;

use crate::State;
use crate::files::is_ignored_entry;
use crate::keymap::ACTIONS;
use crate::settings::{SETTINGS_ALIASES, SettingsPane};
use crate::status::StatusKind;
use crate::status::StatusMessage;
use crate::types::{CenterTab, FocusArea, PickerKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteCommand {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

/// Command ids of `SETTINGS_ALIASES`, in the same order.
const ALIAS_COMMANDS: [&str; SETTINGS_ALIASES.len()] = [
    "settings.alias.tasks",
    "settings.alias.account",
    "settings.alias.skills",
    "settings.alias.artifacts",
    "settings.alias.automations",
    "settings.alias.computer-use",
    "settings.alias.quick-commands",
    "settings.alias.experimental",
];

fn alias_command(
    id: &str,
) -> Option<&'static (&'static str, &'static str, SettingsPane, &'static str)> {
    let at = ALIAS_COMMANDS.iter().position(|command| *command == id)?;
    SETTINGS_ALIASES.get(at)
}

pub(super) const PALETTE_COMMANDS: &[PaletteCommand] = &[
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
fn palette_restores_focus(id: &str) -> bool {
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

/// `#` workspace symbol search running off the UI thread.
pub(super) struct QuickSymbolJob {
    pub(super) job: Job<
        Result<Vec<lumen_workspace::quick::SymbolHit>, lumen_workspace::quick::SymbolSearchError>,
    >,
    pub(super) root: PathBuf,
    pub(super) query: String,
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
            .map(crate::util::relative_text)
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
            .palette
            .quick_job
            .as_ref()
            .is_some_and(|job| job.root == root && job.refresh == refresh)
        {
            self.status = StatusMessage::indexing();
            return;
        }
        let worker_root = root.to_path_buf();
        let runner = self.palette.index_runner;
        self.status = StatusMessage::indexing();
        self.palette.quick_job = Some(QuickJob {
            job: Job::spawn(move || runner(&worker_root)),
            root: root.to_path_buf(),
            refresh,
        });
    }

    /// True while the Quick Open index is being built. Lets the picker show an indexing
    /// state instead of "no files" (the view is not wired to it yet).
    pub fn quick_indexing(&self) -> bool {
        self.palette.quick_job.is_some()
    }

    /// True when the workspace file index hit its primary path cap.
    pub fn quick_index_truncated(&self) -> bool {
        self.palette.quick_index.truncated
    }

    pub(super) fn poll_quick_job(&mut self) -> bool {
        let mut symbol_changed = false;
        if let Some(pending) = self.palette.quick_symbol_job.as_ref() {
            let outcome = match pending.job.poll() {
                JobPoll::Pending => None,
                JobPoll::Done(result) => Some(result),
                JobPoll::Lost => Some(Err(lumen_workspace::quick::SymbolSearchError::Failed(
                    crate::i18n::tr("korean.palette.symbol_search_failed"),
                ))),
            };
            if let Some(result) = outcome
                && let Some(done) = self.palette.quick_symbol_job.take()
            {
                let current_root = lumen_common::paths::canonicalize(&self.ws.cwd)
                    .unwrap_or_else(|_| self.ws.cwd.clone());
                if self.palette.picker == PickerKind::Quick
                    && self.quick_symbol_mode()
                    && done.root == current_root
                    && done.query == self.quick_symbol_query()
                {
                    match result {
                        Ok(hits) => {
                            self.palette.quick_symbols = hits;
                            self.palette.quick_symbol_error = None;
                        }
                        Err(err) => {
                            self.palette.quick_symbols.clear();
                            self.palette.quick_symbol_error = Some(err);
                        }
                    }
                    self.palette.quick_symbol_loading = false;
                    self.palette.picker_index = 0;
                    symbol_changed = true;
                }
            }
        }
        let Some(pending) = self.palette.quick_job.as_ref() else {
            return symbol_changed;
        };
        let index = match pending.job.poll() {
            JobPoll::Pending => return symbol_changed,
            JobPoll::Done(index) => Some(index),
            JobPoll::Lost => None,
        };
        let Some(done) = self.palette.quick_job.take() else {
            return false;
        };
        let current_root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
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
                self.palette.quick_index = index;
                self.palette.quick_root = Some(done.root);
            }
            None => {
                self.palette.quick_root = Some(done.root);
                if indexing {
                    self.status =
                        StatusMessage::error(crate::i18n::tr("state.msg.indexing_failed"));
                }
            }
        }
        if self.palette.picker == PickerKind::Quick && !self.quick_symbol_mode() {
            self.refresh_picker_results();
        }
        true
    }

    pub(super) fn open_quick_picker(&mut self) {
        self.open_quick_picker_query("");
    }

    pub(crate) fn open_quick_picker_query(&mut self, query: &str) {
        self.remember_picker_invoker();
        if self.page().is_some() || self.center_tab() != CenterTab::Chat {
            self.select_center_chat();
        }
        self.palette.picker = PickerKind::Quick;
        self.composer.fields.picker.set_preedit("");
        self.palette.picker_query = lumen_core::textutil::head(query.trim(), 80).to_owned();
        self.palette.picker_index = 0;
        self.chats.searching = false;
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.layout.focused_seam = None;
        self.palette.quick_refresh_attempted = false;
        self.refresh_picker_results();
    }

    pub(crate) fn open_jump_picker(&mut self) {
        self.remember_picker_invoker();
        if self.page().is_some() || self.center_tab() != CenterTab::Chat {
            self.select_center_chat();
        }
        self.palette.picker = PickerKind::Jump;
        self.composer.fields.picker.set_preedit("");
        self.palette.picker_query.clear();
        self.palette.picker_index = 0;
        self.palette.jump_filter = crate::palette_sources::JumpFilter::All;
        self.palette.jump_filter_open = false;
        self.chats.searching = false;
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.layout.focused_seam = None;
        self.palette.quick_refresh_attempted = false;
        self.refresh_picker_results();
    }

    /// True while Quick Open is in `#symbol` mode.
    pub fn quick_symbol_mode(&self) -> bool {
        self.palette.picker_query.trim_start().starts_with('#')
    }

    /// The symbol query without the leading `#`.
    fn quick_symbol_query(&self) -> String {
        self.palette
            .picker_query
            .trim_start()
            .strip_prefix('#')
            .unwrap_or("")
            .trim()
            .to_owned()
    }

    /// True while the `#symbol` search is running.
    pub fn quick_symbol_loading(&self) -> bool {
        self.palette.quick_symbol_loading
    }

    /// Error of the last `#symbol` search, if it failed.
    pub fn quick_symbol_error(&self) -> Option<&lumen_workspace::quick::SymbolSearchError> {
        self.palette.quick_symbol_error.as_ref()
    }

    /// Whether the last symbol search failed because ripgrep is not installed.
    pub fn quick_symbol_missing_rg(&self) -> bool {
        matches!(
            self.palette.quick_symbol_error,
            Some(lumen_workspace::quick::SymbolSearchError::MissingRipgrep)
        )
    }

    /// Human-readable error of the last symbol search (empty while none).
    pub fn quick_symbol_error_message(&self) -> Option<String> {
        self.palette
            .quick_symbol_error
            .as_ref()
            .map(|error| match error {
                lumen_workspace::quick::SymbolSearchError::MissingRipgrep => {
                    crate::i18n::tr("korean.palette.ripgrep_is_not_installed")
                }
                lumen_workspace::quick::SymbolSearchError::Failed(message) => {
                    crate::error_text::localize(message)
                }
            })
    }

    /// Result rows of the `#symbol` search.
    pub fn quick_symbol_results(&self) -> &[lumen_workspace::quick::SymbolHit] {
        &self.palette.quick_symbols
    }

    /// Retry the `#symbol` search (the error/install guidance row's Retry action).
    pub fn quick_symbol_retry(&mut self) {
        if !self.quick_symbol_mode() {
            return;
        }
        self.palette.quick_symbol_job = None;
        self.palette.quick_symbol_loading = false;
        self.palette.quick_symbol_error = None;
        self.palette.quick_symbols.clear();
        self.refresh_picker_results();
    }

    fn start_quick_symbol_job(&mut self, root: &Path, query: &str) {
        let worker_root = root.to_path_buf();
        let worker_query = query.to_owned();
        self.palette.quick_symbol_loading = true;
        self.palette.quick_symbol_error = None;
        self.palette.quick_symbols.clear();
        self.palette.quick_symbol_job = Some(QuickSymbolJob {
            job: Job::spawn(move || {
                lumen_workspace::quick::search_symbols(&worker_root, &worker_query)
            }),
            root: root.to_path_buf(),
            query: query.to_owned(),
        });
    }

    pub(super) fn refresh_picker_results(&mut self) {
        match self.palette.picker {
            PickerKind::Quick if self.quick_symbol_mode() => {
                let need = self.quick_symbol_query();
                if need.is_empty() {
                    self.palette.quick_symbol_job = None;
                    self.palette.quick_symbol_loading = false;
                    self.palette.quick_symbol_error = None;
                    self.palette.quick_symbols.clear();
                    self.palette.picker_index = 0;
                    return;
                }
                let root = lumen_common::paths::canonicalize(&self.ws.cwd)
                    .unwrap_or_else(|_| self.ws.cwd.clone());
                let current = self
                    .palette
                    .quick_symbol_job
                    .as_ref()
                    .is_some_and(|job| job.root == root && job.query == need);
                if !current {
                    self.start_quick_symbol_job(&root, &need);
                }
                self.palette.picker_index = 0;
            }
            PickerKind::Quick => {
                let root = lumen_common::paths::canonicalize(&self.ws.cwd)
                    .unwrap_or_else(|_| self.ws.cwd.clone());
                if self.palette.quick_root.as_deref() != Some(root.as_path()) {
                    // Index this workspace off the UI thread; results arrive from `tick`.
                    self.palette.quick_results.clear();
                    self.palette.picker_index = 0;
                    self.palette.quick_refresh_attempted = false;
                    self.start_quick_job(&root, false);
                    return;
                }
                let results = lumen_workspace::quick::rank(
                    &self.palette.quick_index,
                    &self.palette.picker_query,
                    &self.ws.recent_files,
                    24,
                );
                let path_query =
                    lumen_workspace::quick::parse_location(&self.palette.picker_query).query;
                if results.is_empty()
                    && !path_query.trim().is_empty()
                    && !self.palette.quick_refresh_attempted
                {
                    // Files may have appeared since the index was built: rebuild once.
                    self.palette.quick_refresh_attempted = true;
                    self.start_quick_job(&root, true);
                }
                self.palette.quick_results = results;
                if self.palette.picker_index >= self.palette.quick_results.len() {
                    self.palette.picker_index = self.palette.quick_results.len().saturating_sub(1);
                }
            }
            PickerKind::Jump => {
                let query = self.palette.picker_query.clone();
                self.palette.jump_results = self.build_jump_entries(&query);
                if self.palette.picker_index >= self.palette.jump_results.len() {
                    self.palette.picker_index = self.palette.jump_results.len().saturating_sub(1);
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
        // A remote chat chooses among its host's models.
        if picker == PickerKind::Models && self.remote_open_model_picker() {
            return;
        }
        self.composer.fields.picker.set_preedit("");
        if self.palette.picker == picker {
            self.palette.close();
        } else {
            self.remember_picker_invoker();
            if picker == PickerKind::Models {
                // The rows offer "Sign in" for a CLI without a login.
                self.connections_probe();
            }
            self.palette.picker = picker;
            self.palette.picker_query.clear();
            self.transcript.chat_extras.provider_filter = None;
            self.palette.picker_index = self.current_value_index(picker);
            if picker != PickerKind::None {
                // The worker sheet covers the chat column (and the picker with it): close it.
                if self.fleet.worker_sheet.is_some() {
                    self.close_worker_sheet();
                }
                if self.page().is_some() || self.center_tab() != CenterTab::Chat {
                    self.select_center_chat();
                }
                self.chats.searching = false;
                self.set_focus(FocusArea::Chat);
                self.set_focused_group(PRIMARY_GROUP);
                self.layout.focused_seam = None;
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
            return crate::i18n::text_args(
                self.lang(),
                "fixup.palette.settings_pane",
                &[(
                    "pane",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&crate::i18n::tr_source(
                        title,
                    ))),
                )],
            );
        }
        crate::i18n::id_for_source(command.label).map_or_else(
            || command.label.to_owned(),
            |id| crate::i18n::text(self.lang(), id),
        )
    }

    /// Why a palette command cannot run right now, or `None` when it can.
    pub fn palette_command_disabled_reason(&self, command: PaletteCommand) -> Option<String> {
        if !self.ws.cwd.as_os_str().is_empty() && !self.ws.cwd.is_dir() {
            return Some(crate::i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_workspace",
            ));
        }
        let no_editor = self.code.editor.is_none();
        let no_file = self.code.editor.is_none() && self.preview.viewer.is_none();
        let no_session = self.active_session().is_none();
        match command.id {
            "format" if no_editor => Some(crate::i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_editor",
            )),
            "edit_file" if no_file => Some(crate::i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_file",
            )),
            "close_viewer" if no_file => Some(crate::i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_file",
            )),
            "export" | "rename_session" | "delete_session" if no_session => Some(
                crate::i18n::text(self.lang(), "fixup.palette.disabled.no_session"),
            ),
            "editor.save" if no_editor => Some(crate::i18n::text(
                self.lang(),
                "fixup.palette.disabled.no_editor",
            )),
            "editor.save" if self.code.editor.as_ref().is_some_and(|e| !e.dirty) => Some(
                crate::i18n::text(self.lang(), "fixup.palette.disabled.no_changes"),
            ),
            "remove_workspace" | "rename_workspace" if !self.ws.workspace_attached => Some(
                crate::i18n::text(self.lang(), "fixup.palette.disabled.no_workspace"),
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
                || def.id == crate::keymap::table::HOLD_ACTION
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

    pub fn picker_count(&self) -> usize {
        match self.palette.picker {
            PickerKind::Models => self.filtered_models().len(),
            PickerKind::Modes => 3,
            PickerKind::Efforts => self
                .selected_model()
                .map(|m| m.efforts.len())
                .unwrap_or(Effort::ALL.len()),
            PickerKind::Commands => self.filtered_palette_commands().len(),
            PickerKind::Quick if self.quick_symbol_mode() => self.palette.quick_symbols.len(),
            PickerKind::Quick => self.palette.quick_results.len(),
            PickerKind::Jump => self.palette.jump_results.len(),
            PickerKind::Context => self.context_panel_rows().len(),
            PickerKind::None => 0,
        }
    }

    /// Click on picker row `index`: highlight it and run it.
    pub fn picker_pick(&mut self, index: usize) {
        self.palette.picker_index = index;
        self.picker_activate();
    }

    pub(crate) fn picker_activate(&mut self) {
        let index = self.palette.picker_index;
        let kind = self.palette.picker;
        match kind {
            PickerKind::Models => {
                if let Some(model) = self.filtered_models().get(index).cloned() {
                    if !model.available && self.provider_fix(&model.provider).is_none() {
                        // Without a step of its own it cannot be picked: Enter opens the same
                        // account setup as its Connect button.
                        self.apply_provider_fix(
                            &model.provider,
                            crate::connections::ProviderFix::AddKey,
                        );
                    } else {
                        self.select_model(&model.provider, &model.id);
                        // A model that cannot answer takes the person to what it needs.
                        if !model.available {
                            self.run_provider_fix(&model.provider);
                        }
                    }
                }
            }
            PickerKind::Modes => {
                let mode = match index {
                    0 => HarnessMode::Plan,
                    1 => HarnessMode::Build,
                    2 => HarnessMode::AcceptEdits,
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
                    let invoker = self.frame.menu.picker_return.take();
                    self.execute_palette_command(command.id);
                    if self.palette.picker != PickerKind::None && invoker.is_some() {
                        self.frame.menu.picker_return = invoker;
                    }
                }
            }
            PickerKind::Quick => {
                if self.quick_symbol_mode() {
                    if let Some(hit) = self.palette.quick_symbols.get(index).cloned() {
                        let target = format!("{}:{}", hit.path, hit.line);
                        self.palette.close();
                        self.open_file(&target);
                    }
                } else if let Some(path) = self.palette.quick_results.get(index).cloned() {
                    let location =
                        lumen_workspace::quick::parse_location(&self.palette.picker_query);
                    let target = match (location.line, location.column) {
                        (Some(line), Some(column)) => format!("{path}:{line}:{column}"),
                        (Some(line), None) => format!("{path}:{line}"),
                        (None, _) => path,
                    };
                    self.palette.close();
                    self.open_file(&target);
                }
            }
            PickerKind::Context => {
                self.palette.close();
            }
            PickerKind::Jump => {
                if let Some(entry) = self.palette.jump_results.get(index).cloned() {
                    self.palette.close();
                    self.activate_jump_target(entry.target);
                }
            }
            PickerKind::None => {}
        }
        // Choice and context pickers change state in place: give focus back to the surface that
        // opened them instead of leaving it on the chat column. Quick/Jump hand focus to the
        // opened file and consume the snapshot so no later close restores stale focus.
        match kind {
            PickerKind::Models | PickerKind::Modes | PickerKind::Efforts | PickerKind::Context => {
                if let Some(snapshot) = self.frame.menu.picker_return.take() {
                    self.restore_focus(snapshot);
                }
            }
            PickerKind::Quick | PickerKind::Jump => {
                self.frame.menu.picker_return = None;
            }
            PickerKind::Commands | PickerKind::None => {}
        }
    }

    pub(super) fn handle_quick_open(&mut self, rest: &str) {
        let raw = rest.trim();
        if raw.is_empty() {
            self.open_quick_picker();
            return;
        }
        let query = raw.to_lowercase();
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let mut matches = Vec::new();
        quick_scan(&root, &root, &query, 0, &mut matches);
        if matches.is_empty() {
            self.push_system(crate::i18n::tr_args(
                "korean.palette.no_files_matching",
                &[(
                    "rest",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&rest)),
                )],
            ));
        } else {
            matches.truncate(25);
            self.push_system(crate::i18n::tr_args(
                "korean.palette.matches_n",
                &[("list", crate::i18n::Arg::Str(&matches.join("\n")))],
            ));
        }
    }
}
