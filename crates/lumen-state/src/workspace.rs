//! Workspace switching and local shell commands.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::timeutil::now_secs;

use crate::State;
use crate::drag::Drag;
use crate::model::Msg;
use crate::status::StatusMessage;
use crate::types::PickerKind;
use crate::util::truncate_output;

pub(crate) const RECENT_WORKSPACES_MAX: usize = 12;

/// Bound for `/run` and `!cmd` shell commands.
const LOCAL_COMMAND_TIMEOUT: Duration = Duration::from_secs(20);

impl State {
    pub(crate) fn remember_workspace(&mut self, path: &Path) {
        let text = path.to_string_lossy().into_owned();
        self.store.session_sync.adopted_recent.remove(&text);
        self.ws.recent_workspaces.retain(|entry| entry != &text);
        self.ws.recent_workspaces.insert(0, text);
        self.ws.recent_workspaces.truncate(RECENT_WORKSPACES_MAX);
    }

    /// Switch to `path`. The two filesystem calls here (`is_dir`, `canonicalize`) stay on the
    /// caller's thread: they cost 8 µs on a local disk (12 µs five levels deep, measured by
    /// `probe_workspace_validation_cost`), and everything after them (`cwd`, the viewer, terminal,
    /// quick-open and the file tree) is keyed by the canonical path, which nine callers read
    /// straight after the switch. The slow parts of a switch (file tree, plugins, terminal
    /// restore) already run on workers. A slow network mount would stall here; that is the one
    /// case this would have to become a two-step switch.
    pub fn set_workspace(&mut self, path: &Path) {
        if !path.is_dir() {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.not_a_directory_arg0",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path.display()))),
                )],
            ));
            return;
        }
        if let Some(owner) = self.ws.windows.owner_of(path) {
            let _ = self.ws.windows.request_focus(&owner.id);
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.window.already_open",
                &[(
                    "workspace",
                    lumen_i18n::Arg::Str(&path.display().to_string()),
                )],
            ));
            return;
        }
        // Leaving drops every buffer, so ask about any unsaved one first.
        if lumen_common::paths::canonicalize(path).is_ok_and(|target| target != self.ws.cwd)
            && self.guard_switch_unsaved(path)
        {
            return;
        }
        let previous = self.ws.cwd.clone();
        // The shown pane's state belongs to the workspace being left.
        self.sync_terminal_pane();
        self.ws.cwd =
            lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.ws.windows.set_workspace(&self.ws.cwd);
        if previous != self.ws.cwd {
            // Remember the workspace being left; its tabs, split layout and open buffers come
            // back when it is opened again (in this run or after a restart). The launch folder
            // before any workspace was entered is not a workspace session.
            if self.ws.workspace_attached {
                let leaving = crate::persist::WorkspaceSession::capture(self);
                self.ws
                    .workspace_sessions
                    .insert(crate::persist::ws_key(&previous), leaving);
            }
            self.invalidate_workspace_branch();
            self.invalidate_todos();
            self.code.editor = None;
            self.reset_editor_tabs();
            self.clear_editor_history();
            self.code.edit_mode = false;
            self.preview.viewer = None;
            self.preview.viewer_preview = false;
            self.preview.viewer_scroll = 0.0;
            self.ws.restore_scroll = None;
            self.files.tree.pending_open_line = None;
            self.files.tree.open_seq = self.files.tree.open_seq.saturating_add(1);
            self.terms.term.restored = None;
            self.terms.terminal_error = None;
            self.frame.context_menu = None;
            self.layout.drag = Drag::None;
            self.frame.clear_hover();
            self.set_focused_group(PRIMARY_GROUP);
            self.layout.focused_seam = None;
            // Running shells and agents stay with the workspace being left.
            self.park_terminals(&previous);
            if self.terms.floating.open {
                // Keep the floating shell for the previous workspace and restore this one.
                let old_key = self.terms.floating.active_key.clone();
                self.floating_switch_workspace(&old_key);
            }
            if matches!(self.palette.picker, PickerKind::Quick | PickerKind::Jump) {
                self.palette.close();
                self.palette.picker_index = 0;
            }
            self.palette.jump_results.clear();
            self.palette.quick_results.clear();
            self.palette.quick_root = None;
            self.normalize_terminal_focus();
            self.restore_or_fresh_workbench();
            self.unpark_terminals();
        }
        self.ws.workspace_attached = true;
        self.layout.files_scroll = 0;
        self.refresh_files();
        self.refresh_notes();
        self.refresh_runtime_extensions_async();
        let workspace = self.ws.cwd.clone();
        self.remember_workspace(&workspace);
        self.palette.forget_quick_root();
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.workspace_arg0",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(self.cwd_display()))),
            )],
        ));
        self.announce_pending_hooks();
        self.announce_pending_mcp();
        self.save();
    }

    /// Restore what the entered workspace had, or start it with a fresh session tab.
    fn restore_or_fresh_workbench(&mut self) {
        if let Some(saved) = self
            .ws
            .workspace_sessions
            .remove(&crate::persist::ws_key(&self.ws.cwd))
        {
            saved.restore(self);
        } else {
            let active_id = self
                .active_session()
                .map(|session| session.id.clone())
                .unwrap_or_default();
            let dock = lumen_core::dock::SplitDock::default();
            let session_ids: Vec<String> = self
                .sessions()
                .iter()
                .map(|session| session.id.clone())
                .collect();
            self.layout.bench = lumen_core::workbench::Workbench::restore(
                lumen_core::tabs::TabModel::new(active_id),
                dock,
                crate::types::FocusArea::Chat,
                &session_ids,
            );
        }
    }

    /// Point a headless state at `path` without the desktop side effects of
    /// [`State::set_workspace`] (no file-tree refresh, recents or save).
    /// `/workspace <path>` switches folder (`~` and relative paths resolve against `$HOME` and the
    /// current workspace); without an argument it lists the recent workspaces.
    pub(super) fn slash_workspace(&mut self, rest: &str) {
        let rest = rest.trim();
        if rest.is_empty() {
            let mut lines = vec![format!("Workspace: {}", self.ws.cwd.display())];
            lines.extend(
                self.ws
                    .recent_workspaces
                    .iter()
                    .map(|path| format!("  {path}")),
            );
            lines.push(lumen_i18n::tr_with(
                "korean.msg.switch_with_workspace_path_or_j",
                &[("a1", &crate::os::mod_name())],
            ));
            self.push_system(lines.join("\n"));
            return;
        }
        let rest = &match super::slash::words::one_path(rest, "/workspace [path]") {
            Ok(path) => path,
            Err(message) => {
                self.push_system(message);
                return;
            }
        };
        let expanded = match rest.strip_prefix('~') {
            Some(tail) if tail.is_empty() || tail.starts_with(['/', '\\']) => {
                match lumen_common::host::home_dir() {
                    Some(home) => home.join(tail.trim_start_matches(['/', '\\'])),
                    None => PathBuf::from(rest),
                }
            }
            _ => PathBuf::from(rest),
        };
        let target = if expanded.is_absolute() {
            expanded
        } else {
            self.ws.cwd.join(expanded)
        };
        self.set_workspace(&target);
    }

    /// The folder `lumen serve` was started for: the current workspace, listed first on a paired
    /// phone, and published before the first client connects.
    pub fn serve_workspace(&mut self, path: PathBuf) {
        self.set_headless_workspace(path.clone());
        self.remember_workspace(&path);
        self.save();
        self.flush_saves();
    }

    pub fn set_headless_workspace(&mut self, path: PathBuf) {
        if self.ws.cwd == path {
            return;
        }
        self.ws.cwd = path;
        if self.host.headless {
            self.load_runtime_extensions();
            self.announce_pending_hooks();
            self.announce_pending_mcp();
        }
    }

    /// `/run` and `!cmd`: run the command off the UI thread and append the exchange to the
    /// session that was active when it was issued (`spawn_task` runs the report there).
    pub(super) fn run_local_command(&mut self, command: &str) {
        let command = command.to_owned();
        let cwd = self.ws.cwd.clone();
        let work_command = command.clone();
        self.spawn_task(
            format!("$ {command}"),
            move || run_local(&cwd, &work_command),
            move |s, result| {
                // `run_local` encodes a failure as `Err(text)`: both carry the transcript.
                let (text, error) = match result {
                    Ok(text) => (text, false),
                    Err(text) => (text, true),
                };
                if let Some(session) = s.active_session_mut() {
                    session.messages.push(Msg::user(format!("/run {command}")));
                    let mut msg = Msg::assistant(text);
                    msg.error = error;
                    session.messages.push(msg);
                    session.updated = now_secs();
                }
                s.status = StatusMessage::ready();
                if s.task_in_foreground() {
                    s.transcript.jump_to_end();
                }
                s.save();
            },
        );
    }
}

/// Worker half of `/run`: the transcript text, `Err` when the command failed or timed out.
fn run_local(cwd: &Path, command: &str) -> Result<String, String> {
    match lumen_provider::run_shell_bounded(cwd, command, LOCAL_COMMAND_TIMEOUT) {
        Ok((code, stdout, stderr)) => {
            let mut text = String::new();
            if !stdout.trim().is_empty() {
                text.push_str(&stdout);
            }
            if !stderr.trim().is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&stderr);
            }
            if text.trim().is_empty() {
                text = lumen_i18n::tr_with(
                    "korean.msg.exit_no_output",
                    &[(
                        "a1",
                        &(code
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "timeout".into())),
                    )],
                );
            }
            let shown = format!("$ {command}\n\n{}", truncate_output(&text, 8000));
            if code == Some(0) {
                Ok(shown)
            } else {
                Err(shown)
            }
        }
        Err(err) => Err(lumen_i18n::tr_with(
            "korean.msg.failed_to_run",
            &[("command", &command), ("err", &err)],
        )),
    }
}
