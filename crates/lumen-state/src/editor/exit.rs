//! Unsaved editor text at quit: ask before closing, and keep a copy of anything that would be
//! lost when the close cannot be asked about (a termination signal, a system quit).

use std::path::{Path, PathBuf};

use lumen_core::fsutil::{ensure_private_dir, write_private};

use crate::State;
use crate::overlay_dialogs::{ConfirmFocus, ConfirmKind, ConfirmState};
use crate::status::StatusMessage;
use lumen_editor::editor::EditorState;
use lumen_i18n::{Arg, display_arg, tr, tr_args};

/// Folder in the data directory that receives copies of unsaved buffers.
const BACKUP_DIR: &str = "unsaved";
/// Marker listing backups the user has not been told about yet.
const NOTICE_FILE: &str = "pending-notice";

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ExitGuard {
    /// The next close goes through without asking.
    approved: bool,
    /// The user chose to drop the unsaved text.
    discarded: bool,
}

impl ExitGuard {
    /// The next close was already answered "quit".
    pub(crate) const fn close_approved(self) -> bool {
        self.approved
    }
}

impl State {
    /// The window wants to close. `false` keeps it open and asks about unsaved buffers.
    pub fn allow_close(&mut self) -> bool {
        if self.code.tools.exit.approved {
            return true;
        }
        // A fresh question replaces any install still waiting on an earlier, dismissed one.
        self.app.platform.flow.after_quit = None;
        let dirty = self.unsaved_titles();
        let lost = self.terminals_lost_on_quit();
        // The chat turn, its queued follow-ups and subagent runs all die with the process.
        let working = self.busy() || self.active_agents() > 0 || !self.chat.turn.queue.is_empty();
        if dirty.is_empty() {
            if lost == 0 && !working {
                return true;
            }
            let mut body = Vec::new();
            if working {
                body.push(tr("review_loop.quit.turn_body"));
                let queued = self.chat.turn.queue.len();
                if queued > 0 {
                    body.push(tr_args(
                        "checkpoint.quit.queued",
                        &[("n", Arg::Usize(queued))],
                    ));
                }
            }
            if lost > 0 {
                body.push(tr("editor_files.quit.busy_body"));
            }
            self.set_confirm(ConfirmState {
                kind: ConfirmKind::QuitBusy,
                title: tr(if working {
                    "review_loop.quit.turn_title"
                } else {
                    "editor_files.quit.busy_title"
                }),
                body: body.join(" "),
                confirm_label: tr("editor_files.quit.busy_confirm"),
                destructive: true,
                input: None,
                input_cursor: 0,
                focus: ConfirmFocus::Cancel,
                error: None,
                warning: None,
                dont_ask: false,
                show_dont_ask: false,
                details: None,
            });
            return false;
        }
        let names = display_arg(&dirty.join(", "));
        let mut body = tr_args("editor_files.quit.body", &[("files", Arg::Str(&names))]);
        if lost > 0 {
            body.push(' ');
            body.push_str(&tr("editor_files.quit.busy_body"));
        }
        if working {
            body.push(' ');
            body.push_str(&tr("editor_files.quit.running"));
        }
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::QuitUnsaved,
            title: tr("editor_files.quit.title"),
            body,
            confirm_label: tr("editor_files.quit.discard"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
        false
    }

    /// Titles of every buffer holding unsaved text.
    fn unsaved_titles(&self) -> Vec<String> {
        let dirty: Vec<String> = self
            .editor_tabs()
            .into_iter()
            .filter(|tab| tab.dirty)
            .map(|tab| tab.title)
            .collect();
        if !dirty.is_empty() {
            return dirty;
        }
        // A buffer can be edited before it owns a tab.
        self.code
            .editor
            .as_ref()
            .filter(|editor| editor.dirty)
            .map(|editor| vec![editor.path.clone()])
            .unwrap_or_default()
    }

    /// Ask before a workspace switch drops unsaved buffers. True when the switch must wait.
    pub(crate) fn guard_switch_unsaved(&mut self, path: &Path) -> bool {
        let dirty = self.unsaved_titles();
        if dirty.is_empty() {
            return false;
        }
        let names = display_arg(&dirty.join(", "));
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::SwitchUnsaved {
                path: path.to_path_buf(),
            },
            title: tr("editor_files.switch.title"),
            body: tr_args("editor_files.quit.body", &[("files", Arg::Str(&names))]),
            confirm_label: tr("editor_files.switch.discard"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
        true
    }

    /// Switch dialog: drop the unsaved text and go.
    pub(crate) fn switch_discarding(&mut self, path: &Path) {
        for editor in self.dirty_buffers_mut() {
            editor.dirty = false;
        }
        self.set_workspace(path);
    }

    pub(super) fn dirty_buffers_mut(&mut self) -> impl Iterator<Item = &mut EditorState> {
        let resting = self
            .code
            .tools
            .tabs
            .slots
            .iter_mut()
            .filter_map(|slot| slot.payload.as_mut())
            .filter_map(|payload| payload.editor.as_mut());
        self.code
            .editor
            .as_mut()
            .into_iter()
            .chain(resting)
            .filter(|editor| editor.dirty)
    }

    /// Write every dirty buffer; the failure to report, if one did not reach the disk.
    fn save_all_dirty(&mut self) -> Option<String> {
        let cwd = self.ws.cwd.clone();
        let mut failure = None;
        for editor in self.dirty_buffers_mut() {
            if let Err(err) = editor.save(&cwd) {
                failure = Some(format!("{}: {err}", editor.path));
            }
        }
        failure
    }

    /// Switch dialog: write everything, then go. A failed write stays put.
    pub fn switch_saving_all(&mut self) {
        let Some(path) = self
            .confirm_state()
            .and_then(|confirm| match &confirm.kind {
                ConfirmKind::SwitchUnsaved { path } => Some(path.clone()),
                _ => None,
            })
        else {
            return;
        };
        self.confirm_cancel();
        match self.save_all_dirty() {
            Some(err) => self.report_save_failure(&err),
            None => self.set_workspace(&path),
        }
    }

    fn report_save_failure(&mut self, err: &str) {
        self.status = StatusMessage::error(tr_args(
            "state.msg.save_failed_err",
            &[("err", Arg::Str(&display_arg(&err)))],
        ));
    }

    /// A termination signal cannot wait for an answer: close, keeping copies on the way out.
    pub(crate) fn approve_close(&mut self) {
        self.code.tools.exit.approved = true;
    }

    /// Quit dialog: drop the unsaved text and close.
    pub(crate) fn quit_discarding(&mut self) {
        if let Some(install) = self.app.platform.flow.after_quit.take() {
            // A helper that did not start leaves the app open with its unsaved text.
            if self.run_install(install) {
                self.code.tools.exit.discarded = true;
            }
            return;
        }
        self.code.tools.exit.discarded = true;
        self.approve_close();
        self.request_window_command(lumen_input::WindowCommand::Close);
    }

    /// Quit dialog: write every dirty buffer, then close. A failed write keeps the window open.
    pub fn quit_saving_all(&mut self) {
        self.confirm_cancel();
        if let Some(err) = self.save_all_dirty() {
            self.report_save_failure(&err);
            return;
        }
        if let Some(install) = self.app.platform.flow.after_quit.take() {
            self.run_install(install);
            return;
        }
        self.approve_close();
        self.request_window_command(lumen_input::WindowCommand::Close);
    }

    /// On drop: copy every buffer that is still dirty, unless the user discarded it.
    pub(crate) fn backup_unsaved_buffers(&self) {
        if self.code.tools.exit.discarded {
            return;
        }
        let resting = self
            .code
            .tools
            .tabs
            .slots
            .iter()
            .filter_map(|slot| slot.payload.as_ref())
            .filter_map(|payload| payload.editor.as_ref());
        let dirty: Vec<_> = self
            .code
            .editor
            .iter()
            .chain(resting)
            .filter(|editor| editor.dirty)
            .collect();
        if dirty.is_empty() {
            return;
        }
        let dir = self.host.data_dir.join(BACKUP_DIR);
        if ensure_private_dir(&dir).is_err() {
            return;
        }
        let stamp = lumen_core::timeutil::now_secs();
        let mut written = 0_usize;
        for (index, editor) in dirty.into_iter().enumerate() {
            let name = Path::new(&editor.path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let target = dir.join(format!("{stamp}-{}-{index}-{name}", std::process::id()));
            if write_private(&target, editor.text.as_bytes()).is_ok() {
                written += 1;
            }
        }
        if written > 0 {
            let _ = write_private(&dir.join(NOTICE_FILE), b"");
        }
    }

    /// At launch: say once where the copies of unsaved text went.
    pub(crate) fn notice_unsaved_backups(&mut self) {
        let dir: PathBuf = self.host.data_dir.join(BACKUP_DIR);
        if std::fs::remove_file(dir.join(NOTICE_FILE)).is_ok() {
            let shown = display_arg(&dir.display());
            self.status = StatusMessage::info(tr_args(
                "editor_files.quit.recovered",
                &[("path", Arg::Str(&shown))],
            ));
        }
    }
}
