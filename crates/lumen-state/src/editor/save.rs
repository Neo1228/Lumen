//! Edit mode, save, reload and the unsaved / conflict prompts.

use super::*;
use crate::State;
use crate::files::path_label;
use crate::status::StatusMessage;
use crate::types::FocusArea;

impl State {
    // ---- mode, save, reload -------------------------------------------------------------------

    pub fn enter_edit_mode(&mut self) {
        let Some(viewer) = self.viewer.as_ref() else {
            self.status = StatusMessage::error("No open file to edit");
            return;
        };
        if viewer.is_binary {
            self.status = StatusMessage::info("Binary files cannot be edited");
            return;
        }
        if viewer.path.starts_with("git diff") || viewer.path.starts_with("git status") {
            self.status = StatusMessage::info("Generated output cannot be edited");
            return;
        }
        if let Some(existing) = self.editor.as_ref().filter(|editor| editor.dirty) {
            if existing.path == viewer.path {
                let lines = editor_plain_lines(&existing.text);
                let path = existing.path.clone();
                self.edit_mode = true;
                self.set_focus(FocusArea::Viewer);
                if let Some(viewer) = self.viewer.as_mut() {
                    viewer.lines = lines;
                }
                self.status = StatusMessage::info(format!(
                    "Editing {} · unsaved · Esc to leave · {}+S to save",
                    path_label(&path),
                    crate::os::mod_name()
                ));
            } else {
                self.status = StatusMessage::info(format!(
                    "Unsaved edits for {} · /save or /reload before editing another file",
                    existing.path
                ));
            }
            return;
        }
        match lumen_editor::editor::load(&self.cwd, &viewer.path, EDITOR_MAX_BYTES) {
            Ok(editor) => {
                self.status = StatusMessage::info(format!(
                    "Editing {} · Esc to leave · {}+S to save",
                    path_label(&editor.path),
                    crate::os::mod_name()
                ));
                let lines = editor_plain_lines(&editor.text);
                if let Some(viewer) = self.viewer.as_mut() {
                    viewer.lines = lines;
                }
                self.editor = Some(editor);
                self.clear_editor_history();
                self.configure_editor_style();
                self.edit_mode = true;
                self.set_focus(FocusArea::Viewer);
                self.lsp_open_editor();
            }
            Err(err) if err == "file exceeds max_bytes" => {
                self.status = StatusMessage::info(format!(
                    "{} is larger than {} KB: it stays read-only in the viewer (no editing, no language server)",
                    path_label(&viewer.path),
                    EDITOR_MAX_BYTES / 1024
                ));
            }
            Err(err) => self.status = StatusMessage::error(format!("Edit failed: {err}")),
        }
    }

    /// A different file takes the viewer: a clean buffer (kept after a save) goes away with it.
    pub(crate) fn drop_clean_editor(&mut self) {
        if self.editor.as_ref().is_some_and(|editor| !editor.dirty) {
            self.tools.reenter_edit = self.tools.reenter_edit || self.edit_mode;
            self.lsp_close_editor();
            self.edit_mode = false;
            self.editor = None;
            self.clear_editor_history();
        }
    }

    pub(crate) fn exit_edit_mode(&mut self) {
        if self.edit_mode {
            if !self.editor.as_ref().is_some_and(|editor| editor.dirty) {
                self.lsp_close_editor();
            }
            let dirty = self.editor.as_ref().is_some_and(|editor| editor.dirty);
            self.edit_mode = false;
            if dirty {
                self.status =
                    StatusMessage::info("Left edit mode with unsaved changes (editor kept)");
            } else {
                self.editor = None;
                self.clear_editor_history();
                self.status = StatusMessage::info("Viewer");
            }
        }
    }

    pub fn save_editor(&mut self, force: bool) {
        if self.editor.is_none() {
            self.status = StatusMessage::info("Nothing to save");
            return;
        }
        if self.format_on_save {
            // Format on a worker thread, then save from `poll_format_job`.
            self.start_format_job(Some(force));
            return;
        }
        self.save_editor_now(force);
    }

    pub(super) fn save_editor_now(&mut self, force: bool) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let result = if force {
            editor.force_save(&self.cwd)
        } else {
            editor.save(&self.cwd)
        };
        match result {
            Ok(()) => {
                if let Some(viewer) = self.viewer.as_mut() {
                    viewer.lines = editor_plain_lines(&editor.text);
                    viewer.truncated = false;
                    viewer.size = editor.text.len() as u64;
                }
                self.status = StatusMessage::success(format!("Saved {}", path_label(&editor.path)));
                // Saving keeps editing: the buffer, caret and undo history stay.
                self.notify_lsp_saved();
                self.save();
                self.run_after_save();
            }
            Err(err) if err == "disk changed" => {
                self.status = StatusMessage::info(format!(
                    "{} changed on disk · /save! to overwrite · /reload to reload",
                    editor.path
                ));
                self.tools.prompt = Some(EditPrompt::Conflict);
            }
            Err(err) => self.status = StatusMessage::error(format!("Save failed: {err}")),
        }
    }

    pub fn reload_editor(&mut self) {
        let Some(editor) = self.editor.as_mut() else {
            self.status = StatusMessage::info("Nothing to reload");
            return;
        };
        match editor.reload_with_limit(&self.cwd, Some(EDITOR_MAX_BYTES)) {
            Ok(()) => {
                editor.anchor = None;
                let lines = editor_plain_lines(&editor.text);
                let size = editor.text.len() as u64;
                let path = editor.path.clone();
                if let Some(viewer) = self.viewer.as_mut() {
                    viewer.lines = lines;
                    viewer.size = size;
                    viewer.truncated = false;
                }
                self.clear_editor_history();
                self.status = StatusMessage::success(format!("Reloaded {}", path_label(&path)));
            }
            Err(err) => self.status = StatusMessage::error(format!("Reload failed: {err}")),
        }
    }

    // ---- unsaved / conflict prompts -----------------------------------------------------------

    pub fn edit_prompt(&self) -> Option<&EditPrompt> {
        self.tools.prompt.as_ref()
    }

    /// Ask what to do with unsaved edits before `action` (opening another file, going back to the
    /// file list, leaving edit mode). Runs `action` at once when the buffer is clean.
    pub(crate) fn guard_unsaved(&mut self, action: PendingAction) -> bool {
        let Some(editor) = self.editor.as_ref().filter(|editor| editor.dirty) else {
            return false;
        };
        self.status = StatusMessage::info(format!(
            "Unsaved edits for {} · choose Save, Discard or Cancel",
            editor.path
        ));
        self.tools.prompt = Some(EditPrompt::Unsaved(action));
        true
    }

    /// `close_viewer` entry point: prompt when dirty, otherwise drop a clean editor.
    pub(crate) fn guard_close_viewer(&mut self) -> bool {
        if self.guard_unsaved(PendingAction::CloseViewer) {
            return true;
        }
        if self.editor.is_some() {
            self.edit_mode = false;
            self.editor = None;
            self.clear_editor_history();
        }
        false
    }

    /// Drop the unsaved buffer and show the file as it is on disk.
    pub fn discard_editor(&mut self) {
        if let Some(editor) = self.editor.take() {
            let lines = editor_plain_lines(&editor.original_text);
            let size = editor.original_text.len() as u64;
            if let Some(viewer) = self.viewer.as_mut() {
                viewer.lines = lines;
                viewer.size = size;
            }
        }
        self.edit_mode = false;
        self.clear_editor_history();
        self.status = StatusMessage::info("Discarded unsaved edits");
    }

    pub fn resolve_edit_prompt(&mut self, choice: PromptChoice) {
        let Some(prompt) = self.tools.prompt.clone() else {
            return;
        };
        match (prompt, choice) {
            (_, PromptChoice::Cancel) => {
                self.tools.prompt = None;
                self.tools.after_save = None;
                self.status = StatusMessage::info("Kept editing");
            }
            (EditPrompt::Unsaved(action), PromptChoice::Save) => {
                self.tools.prompt = None;
                self.tools.after_save = Some(action);
                self.save_editor(false);
            }
            (EditPrompt::Unsaved(action), PromptChoice::Discard) => {
                self.tools.prompt = None;
                self.discard_editor();
                self.run_pending(action);
            }
            (EditPrompt::Conflict, PromptChoice::Overwrite) => {
                self.tools.prompt = None;
                self.save_editor(true);
            }
            (EditPrompt::Conflict, PromptChoice::Reload) => {
                self.tools.prompt = None;
                self.tools.after_save = None;
                self.reload_editor();
            }
            _ => {}
        }
    }

    pub(super) fn run_after_save(&mut self) {
        if let Some(action) = self.tools.after_save.take() {
            self.run_pending(action);
        }
    }

    pub(super) fn run_pending(&mut self, action: PendingAction) {
        match action {
            PendingAction::Open(raw) => self.open_file(&raw),
            PendingAction::CloseViewer => self.close_viewer(),
            PendingAction::LeaveEdit => self.exit_edit_mode(),
            PendingAction::CloseTab(index) => self.close_editor_tab(index),
        }
    }
}
