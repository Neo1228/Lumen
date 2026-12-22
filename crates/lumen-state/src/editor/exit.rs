//! Unsaved editor text at quit: ask before closing, and keep a copy of anything that would be
//! lost when the close cannot be asked about (a termination signal, a system quit).

use std::path::{Path, PathBuf};

use lumen_core::fsutil::{ensure_private_dir, write_private};

use crate::State;
use crate::i18n::{Arg, display_arg, tr, tr_args};
use crate::overlay_dialogs::{ConfirmFocus, ConfirmKind, ConfirmState};
use crate::status::StatusMessage;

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

impl State {
    /// The window wants to close. `false` keeps it open and asks about unsaved buffers.
    pub fn allow_close(&mut self) -> bool {
        if self.tools.exit.approved {
            return true;
        }
        let dirty: Vec<String> = self
            .editor_tabs()
            .into_iter()
            .filter(|tab| tab.dirty)
            .map(|tab| tab.title)
            .collect();
        let dirty = if dirty.is_empty() {
            // A buffer can be edited before it owns a tab.
            self.editor
                .as_ref()
                .filter(|editor| editor.dirty)
                .map(|editor| vec![editor.path.clone()])
                .unwrap_or_default()
        } else {
            dirty
        };
        if dirty.is_empty() {
            return true;
        }
        let names = display_arg(&dirty.join(", "));
        let mut body = tr_args("editor_files.quit.body", &[("files", Arg::Str(&names))]);
        if self.busy() {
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

    /// A termination signal cannot wait for an answer: close, keeping copies on the way out.
    pub(crate) fn approve_close(&mut self) {
        self.tools.exit.approved = true;
    }

    /// Quit dialog: drop the unsaved text and close.
    pub(crate) fn quit_discarding(&mut self) {
        self.tools.exit.discarded = true;
        self.approve_close();
        self.request_window_command(lumen_input::WindowCommand::Close);
    }

    /// Quit dialog: write every dirty buffer, then close. A failed write keeps the window open.
    pub fn quit_saving_all(&mut self) {
        self.confirm_cancel();
        let cwd = self.cwd.clone();
        let mut failure = None;
        let resting = self
            .tools
            .tabs
            .slots
            .iter_mut()
            .filter_map(|slot| slot.payload.as_mut())
            .filter_map(|payload| payload.editor.as_mut());
        for editor in self.editor.as_mut().into_iter().chain(resting) {
            if editor.dirty
                && let Err(err) = editor.save(&cwd)
            {
                failure = Some(format!("{}: {err}", editor.path));
            }
        }
        if let Some(err) = failure {
            self.status = StatusMessage::error(tr_args(
                "state.msg.save_failed_err",
                &[("err", Arg::Str(&display_arg(&err)))],
            ));
            return;
        }
        self.approve_close();
        self.request_window_command(lumen_input::WindowCommand::Close);
    }

    /// On drop: copy every buffer that is still dirty, unless the user discarded it.
    pub(crate) fn backup_unsaved_buffers(&self) {
        if self.tools.exit.discarded || self.store.session_only_writer {
            return;
        }
        let resting = self
            .tools
            .tabs
            .slots
            .iter()
            .filter_map(|slot| slot.payload.as_ref())
            .filter_map(|payload| payload.editor.as_ref());
        let dirty: Vec<_> = self
            .editor
            .iter()
            .chain(resting)
            .filter(|editor| editor.dirty)
            .collect();
        if dirty.is_empty() {
            return;
        }
        let dir = self.data_dir.join(BACKUP_DIR);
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
            let target = dir.join(format!("{stamp}-{index}-{name}"));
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
        let dir: PathBuf = self.data_dir.join(BACKUP_DIR);
        if std::fs::remove_file(dir.join(NOTICE_FILE)).is_ok() {
            let shown = display_arg(&dir.display());
            self.status = StatusMessage::info(tr_args(
                "editor_files.quit.recovered",
                &[("path", Arg::Str(&shown))],
            ));
        }
    }
}
