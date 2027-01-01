//! Edit mode, save, reload and the unsaved / conflict prompts.

use super::*;
use crate::State;
use crate::files::path_label;
use crate::status::StatusMessage;
use crate::types::FocusArea;
use lumen_editor::editor::{DISK_CHANGED, NO_SAFETY_COPY, READ_ONLY};

impl State {
    // ---- mode, save, reload -------------------------------------------------------------------

    pub fn enter_edit_mode(&mut self) {
        // Entering the text editor from the header shows the text; cell edits set `internal`.
        if !self.code.tools.table.internal {
            self.code.tools.table.keep = false;
        }
        let Some(viewer) = self.preview.viewer.as_ref() else {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.no_open_file_to_edit"));
            return;
        };
        if viewer.is_binary {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.binary_files_cannot_be_edited"));
            return;
        }
        if viewer.path.starts_with("git diff") || viewer.path.starts_with("git status") {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.generated_output_cannot_be_edited",
            ));
            return;
        }
        if let Some(existing) = self.code.editor.as_ref().filter(|editor| editor.dirty) {
            if existing.path == viewer.path {
                let lines = editor_plain_lines(&existing.text);
                let path = existing.path.clone();
                self.code.edit_mode = true;
                self.set_focus(FocusArea::Viewer);
                if let Some(viewer) = self.preview.viewer.as_mut() {
                    viewer.lines = std::sync::Arc::new(lines);
                }
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.editing_arg0_unsaved_esc_to_leave_arg1_s_to_save",
                    &[
                        (
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path_label(&path)))),
                        ),
                        (
                            "arg1",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                &(crate::os::mod_name()),
                            )),
                        ),
                    ],
                ));
            } else {
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.unsaved_edits_for_arg0_save_or_reload_before_editing_ano_882e385",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(existing.path))),
                    )],
                ));
            }
            return;
        }
        // The viewer already cut it: do not read it all again to be told so.
        let loaded = if viewer.lines.is_cut() {
            Err(lumen_editor::editor::TOO_MANY_LINES.to_owned())
        } else {
            lumen_editor::editor::load(&self.ws.cwd, &viewer.path, editor_limit(&viewer.path))
        };
        match loaded {
            Ok(editor) => {
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.editing_arg0_esc_to_leave_arg1_s_to_save",
                    &[
                        (
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                &(path_label(&editor.path)),
                            )),
                        ),
                        (
                            "arg1",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                &(crate::os::mod_name()),
                            )),
                        ),
                    ],
                ));
                let lines = editor_plain_lines(&editor.text);
                if let Some(viewer) = self.preview.viewer.as_mut() {
                    viewer.lines = std::sync::Arc::new(lines);
                }
                self.code.editor = Some(editor);
                self.clear_editor_history();
                self.configure_editor_style();
                self.code.edit_mode = true;
                self.set_focus(FocusArea::Viewer);
                self.lsp_open_editor();
                self.trim_tab_text();
            }
            Err(err) if err == "file exceeds max_bytes" => {
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.arg0_is_larger_than_arg1_kb_it_stays_read_only_in_the_vi_3287ef3",
                    &[
                        (
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                &(path_label(&viewer.path)),
                            )),
                        ),
                        (
                            "arg1",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                &(EDITOR_MAX_BYTES / 1024),
                            )),
                        ),
                    ],
                ));
            }
            Err(err) if err == lumen_editor::editor::TOO_MANY_LINES => {
                self.status = StatusMessage::info(lumen_i18n::text_args(
                    self.lang(),
                    "editor_files.limits.lines",
                    &[(
                        "limit",
                        lumen_i18n::Arg::Usize(lumen_core::textlines::MAX_LINES),
                    )],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.edit_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ))
            }
        }
    }

    /// Open `text` in edit mode as the unsaved contents of the new workspace file `relative`,
    /// whose folder exists. Nothing is written until the user saves.
    pub(crate) fn open_unsaved_file(&mut self, relative: &str, text: String) {
        self.close_page();
        self.begin_opened_tab();
        self.drop_clean_editor();
        self.preview.viewer = Some(crate::types::ViewerState {
            rev: 0,
            path: relative.to_owned(),
            is_binary: false,
            size: text.len() as u64,
            lines: std::sync::Arc::new(editor_plain_lines(&text)),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.code.editor = Some(lumen_editor::editor::EditorState::unsaved_file(
            relative.to_owned(),
            text,
        ));
        self.clear_editor_history();
        self.configure_editor_style();
        self.code.edit_mode = true;
        self.preview.viewer_preview = false;
        self.preview.viewer_split_preview = false;
        self.preview.viewer_scroll = 0.0;
        if !self.editor_in_centre() {
            self.reveal_inspector();
        }
        self.palette.picker = crate::types::PickerKind::None;
        self.finish_opened_tab();
        self.set_focus(FocusArea::Viewer);
        self.show_editor_centre(relative);
    }

    /// A different file takes the viewer: a clean buffer (kept after a save) goes away with it.
    pub(crate) fn drop_clean_editor(&mut self) {
        if self
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.dirty)
        {
            self.code.tools.reenter_edit = self.code.tools.reenter_edit || self.code.edit_mode;
            self.lsp_close_editor();
            self.code.edit_mode = false;
            self.code.editor = None;
            self.clear_editor_history();
        }
    }

    pub(crate) fn exit_edit_mode(&mut self) {
        if self.code.edit_mode {
            if !self.code.editor.as_ref().is_some_and(|editor| editor.dirty) {
                self.lsp_close_editor();
            }
            let dirty = self.code.editor.as_ref().is_some_and(|editor| editor.dirty);
            self.code.edit_mode = false;
            if dirty {
                self.status = StatusMessage::info(lumen_i18n::tr(
                    "state.msg.left_edit_mode_with_unsaved_changes_editor_kept",
                ));
            } else {
                // The viewer shows a notebook's file again, not the cell text.
                if let Some(json) = self
                    .code
                    .editor
                    .as_ref()
                    .filter(|editor| editor.notebook.is_some())
                    .map(lumen_editor::editor::EditorState::disk_text)
                    && let Some(viewer) = self.preview.viewer.as_mut()
                {
                    viewer.lines = std::sync::Arc::new(editor_plain_lines(&json));
                    viewer.rev = viewer.rev.wrapping_add(1);
                }
                self.code.editor = None;
                self.clear_editor_history();
                self.status = StatusMessage::info(lumen_i18n::tr("state.msg.viewer"));
            }
        }
    }

    pub fn save_editor(&mut self, force: bool) {
        if self.code.editor.is_none() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.nothing_to_save"));
            return;
        }
        if self.code.format_on_save {
            // Format on a worker thread, then save from `poll_format_job`.
            self.start_format_job(Some(force));
            return;
        }
        self.save_editor_now(force);
    }

    pub(super) fn save_editor_now(&mut self, force: bool) {
        self.tidy_editor_text_for_save();
        if self.queue_editor_save(force) {
            return;
        }
        let trace = self.editor_save_trace();
        let Some(editor) = self.code.editor.as_mut() else {
            return;
        };
        let before =
            crate::skill_review::may_be_pinned(&editor.path).then(|| editor.original_text.clone());
        let result = if force {
            editor.force_save(&self.ws.cwd)
        } else {
            editor.save(&self.ws.cwd)
        };
        let editor_path = editor.path.clone();
        match result {
            Ok(()) => {
                if let Some(trace) = trace {
                    trace.finish();
                }
                if let Some(viewer) = self.preview.viewer.as_mut() {
                    viewer.lines = std::sync::Arc::new(editor_plain_lines(&editor.text));
                    viewer.truncated = false;
                    viewer.size = editor.text.len() as u64;
                }
                self.status = StatusMessage::success(lumen_i18n::tr_args(
                    "state.msg.saved_arg0",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path_label(&editor.path)))),
                    )],
                ));
                // Saving keeps editing: the buffer, caret and undo history stay.
                self.notify_lsp_saved();
                let saved = editor_path;
                if let Some(before) = before {
                    self.content_saved_in_editor(&saved, &before);
                }
                self.remote_after_save(&saved);
                self.save();
                self.run_after_save();
            }
            Err(err) if err.starts_with(NO_SAFETY_COPY) => self.ask_about_no_copy(&err),
            Err(err) if err == READ_ONLY => self.ask_about_read_only(&editor_path),
            Err(err) if err == DISK_CHANGED => {
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.arg0_changed_on_disk_save_to_overwrite_reload_to_reload",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(editor.path))),
                    )],
                ));
                self.code.tools.prompt = Some(EditPrompt::Conflict);
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.save_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ))
            }
        }
    }

    /// Say that the file may not be written, and offer to overwrite it.
    pub(super) fn ask_about_read_only(&mut self, path: &str) {
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.arg0_is_read_only",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
            )],
        ));
        self.code.tools.prompt = Some(EditPrompt::ReadOnly);
    }

    /// Say why no safety copy could be made, and offer to save without one.
    pub(super) fn ask_about_no_copy(&mut self, err: &str) {
        self.status = StatusMessage::error(lumen_i18n::tr_args(
            "state.msg.save_failed_err",
            &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
        ));
        self.code.tools.prompt = Some(EditPrompt::NoSafetyCopy);
    }

    /// The user accepted a save that cannot be undone by a crash.
    fn save_without_safety_copy(&mut self) {
        let Some(editor) = self.code.editor.as_mut() else {
            return;
        };
        match editor.save_without_copy(&self.ws.cwd) {
            Ok(()) => {
                let size = editor.text.len() as u64;
                let lines = editor_plain_lines(&editor.text);
                let path = editor.path.clone();
                if let Some(viewer) = self.preview.viewer.as_mut() {
                    viewer.lines = std::sync::Arc::new(lines);
                    viewer.size = size;
                }
                self.status = StatusMessage::success(lumen_i18n::tr_args(
                    "state.msg.saved_arg0",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path_label(&path))),
                    )],
                ));
                self.notify_lsp_saved();
                self.run_after_save();
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.save_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
            }
        }
    }

    /// Reload from disk after the user chose to drop their edits: the discarded text stays one
    /// undo step away, so a mis-click is not a loss.
    fn reload_editor_keeping_draft(&mut self) {
        let draft = self
            .code
            .editor
            .as_ref()
            .filter(|editor| editor.dirty)
            .map(|editor| editor.text.clone());
        self.reload_editor();
        let Some(draft) = draft else {
            return;
        };
        let Some(disk) = self.code.editor.as_ref().map(|editor| editor.text.clone()) else {
            return;
        };
        if draft == disk {
            return;
        }
        // Two steps of their own: the draft, then the file as it is on disk.
        self.edit_buffer(|field| {
            field.replace_all(&draft);
            field.replace_all(&disk);
        });
        self.status =
            StatusMessage::success(lumen_i18n::tr("editor_files.save.reloaded_undo_hint"));
    }

    pub fn reload_editor(&mut self) {
        let Some(editor) = self.code.editor.as_mut() else {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.nothing_to_reload"));
            return;
        };
        let limit = editor_limit(&editor.path);
        match editor.reload_with_limit(&self.ws.cwd, Some(limit)) {
            Ok(()) => {
                editor.anchor = None;
                let lines = editor_plain_lines(&editor.text);
                let size = editor.text.len() as u64;
                let path = editor.path.clone();
                if let Some(viewer) = self.preview.viewer.as_mut() {
                    viewer.lines = std::sync::Arc::new(lines);
                    viewer.size = size;
                    viewer.truncated = false;
                }
                self.clear_editor_history();
                self.status = StatusMessage::success(lumen_i18n::tr_args(
                    "state.msg.reloaded_arg0",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path_label(&path)))),
                    )],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.reload_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ))
            }
        }
    }

    // ---- unsaved / conflict prompts -----------------------------------------------------------

    pub fn edit_prompt(&self) -> Option<&EditPrompt> {
        self.code.tools.prompt.as_ref()
    }

    /// Ask what to do with unsaved edits before `action` (opening another file, going back to the
    /// file list, leaving edit mode). Runs `action` at once when the buffer is clean.
    pub(crate) fn guard_unsaved(&mut self, action: PendingAction) -> bool {
        let Some(editor) = self.code.editor.as_ref().filter(|editor| editor.dirty) else {
            return false;
        };
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.unsaved_edits_for_arg0_choose_save_discard_or_cancel",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(editor.path))),
            )],
        ));
        self.code.tools.prompt = Some(EditPrompt::Unsaved(action));
        true
    }

    /// `close_viewer` entry point: prompt when dirty, otherwise drop a clean editor.
    pub(crate) fn guard_close_viewer(&mut self) -> bool {
        if self.guard_unsaved(PendingAction::CloseViewer) {
            return true;
        }
        if self.code.editor.is_some() {
            self.code.edit_mode = false;
            self.code.editor = None;
            self.clear_editor_history();
        }
        false
    }

    /// Drop the unsaved buffer and show the file as it is on disk.
    pub fn discard_editor(&mut self) {
        if let Some(editor) = self.code.editor.take() {
            let lines = editor_plain_lines(&editor.original_text);
            let size = editor.original_text.len() as u64;
            if let Some(viewer) = self.preview.viewer.as_mut() {
                viewer.lines = std::sync::Arc::new(lines);
                viewer.size = size;
            }
        }
        self.code.edit_mode = false;
        self.clear_editor_history();
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.discarded_unsaved_edits"));
    }

    pub fn resolve_edit_prompt(&mut self, choice: PromptChoice) {
        let Some(prompt) = self.code.tools.prompt.clone() else {
            return;
        };
        match (prompt, choice) {
            (_, PromptChoice::Cancel) => {
                self.code.tools.prompt = None;
                self.code.tools.after_save = None;
                self.status = StatusMessage::info(lumen_i18n::tr("state.msg.kept_editing"));
            }
            (EditPrompt::Unsaved(action), PromptChoice::Save) => {
                self.code.tools.prompt = None;
                self.code.tools.after_save = Some(action);
                self.save_editor(false);
            }
            (EditPrompt::Unsaved(action), PromptChoice::Discard) => {
                self.code.tools.prompt = None;
                self.discard_editor();
                self.run_pending(action);
            }
            (EditPrompt::Conflict, PromptChoice::Compare) => {
                self.compare_editor_with_disk();
            }
            (EditPrompt::NoSafetyCopy, PromptChoice::Overwrite) => {
                self.code.tools.prompt = None;
                self.save_without_safety_copy();
            }
            (EditPrompt::Conflict | EditPrompt::ReadOnly, PromptChoice::Overwrite) => {
                self.code.tools.prompt = None;
                self.save_editor(true);
            }
            (EditPrompt::Conflict, PromptChoice::Reload) => {
                self.code.tools.prompt = None;
                self.code.tools.after_save = None;
                self.reload_editor_keeping_draft();
            }
            _ => {}
        }
    }

    pub(super) fn run_after_save(&mut self) {
        if let Some(action) = self.code.tools.after_save.take() {
            self.run_pending(action);
        }
    }

    pub(super) fn run_pending(&mut self, action: PendingAction) {
        match action {
            PendingAction::Open(raw) => self.open_file(&raw),
            PendingAction::CloseViewer => self.close_viewer(),
            PendingAction::LeaveEdit => self.exit_edit_mode(),
            PendingAction::CloseTab(index) => self.close_editor_tab_confirmed(index),
        }
    }
}
