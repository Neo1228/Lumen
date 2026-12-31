//! Unsaved buffers are written before a turn starts: an agent reads the disk, not the editor.

use std::path::Path;

use super::save_queue::SaveWait;
use crate::State;
use crate::notify::ToastKind;

impl State {
    pub fn set_save_before_turn(&mut self, on: bool) {
        self.edit_pane_prefs(|prefs| prefs.save_before_turn = on);
    }

    /// Write every dirty buffer under `folder` as it stands (no formatting) and say which. A
    /// buffer in conflict with the disk, or one whose file was never written, stays unsaved.
    /// A save already running cannot be overtaken: the returned wait holds the turn until it
    /// has landed.
    pub(crate) fn save_before_turn(&mut self, folder: &Path) -> Option<SaveWait> {
        if !self.pane_prefs().save_before_turn {
            return None;
        }
        let cwd = self.ws.cwd.clone();
        let wait = self.hold_turn_for_save(folder);
        let in_flight = self.save_in_flight_path().map(str::to_owned);
        let trace = self
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty)
            .then(|| self.editor_save_trace())
            .flatten();
        let foreground = self.code.editor.as_ref().map(|editor| editor.path.clone());
        let (mut saved, mut kept) = (Vec::new(), Vec::new());
        for editor in self.dirty_buffers_mut() {
            if editor.never_saved()
                || in_flight.as_ref() == Some(&editor.path)
                || !cwd.join(&editor.path).starts_with(folder)
            {
                continue;
            }
            if !editor.conflict && editor.save(&cwd).is_ok() {
                saved.push(editor.path.clone());
            } else {
                kept.push(editor.path.clone());
            }
        }
        if let Some(trace) = trace
            && foreground.is_some_and(|path| saved.contains(&path))
        {
            trace.finish();
        }
        self.after_turn_save(&saved);
        self.report_turn_save(&saved, &kept);
        wait
    }

    /// Bring the views and servers up to date with the files just written.
    pub(super) fn after_turn_save(&mut self, saved: &[String]) {
        if let (Some(viewer), Some(editor)) =
            (self.preview.viewer.as_mut(), self.code.editor.as_ref())
            && viewer.path == editor.path
            && saved.contains(&editor.path)
        {
            viewer.lines = std::sync::Arc::new(super::editor_plain_lines(&editor.text));
            viewer.size = editor.text.len() as u64;
            viewer.truncated = false;
            self.notify_lsp_saved();
        }
        for path in saved {
            self.remote_after_save(path);
        }
    }

    pub(super) fn report_turn_save(&mut self, saved: &[String], kept: &[String]) {
        for (kind, id, files) in [
            (ToastKind::Job, "editor_files.turn_save.saved", saved),
            (ToastKind::Error, "editor_files.turn_save.kept", kept),
        ] {
            if !files.is_empty() {
                let title = lumen_i18n::tr(id);
                self.push_toast(kind, &title, &files.join(", "), "", None);
            }
        }
    }
}
