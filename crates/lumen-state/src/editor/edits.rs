//! Editing helpers shared by both editing modes: comment toggle, indentation style, the pause
//! that ends an undo group, and watching the file on disk.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_editor::indent::{self, IndentStyle};

use super::*;
use crate::State;
use crate::status::StatusMessage;

/// A pause this long between edits starts a new undo step.
const UNDO_PAUSE: Duration = Duration::from_millis(1000);
/// How often the open file is compared with the disk.
const DISK_POLL: Duration = Duration::from_millis(1000);

/// Default indentation for a language that gives the file no hints.
fn default_indent(language: &str) -> IndentStyle {
    match language {
        "go" => IndentStyle::Tabs,
        "typescript" | "javascript" | "json" | "yaml" | "toml" | "markdown" => {
            IndentStyle::Spaces(2)
        }
        _ => IndentStyle::Spaces(4),
    }
}

impl State {
    /// Language id of the open file (`plaintext` when unknown).
    pub(crate) fn editor_language(&self) -> &'static str {
        self.code.editor.as_ref().map_or("plaintext", |editor| {
            language_id_for_path(Path::new(&editor.path))
        })
    }

    /// Detect the file's indentation and tell both editing modes about it.
    pub(super) fn configure_editor_style(&mut self) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let language = language_id_for_path(Path::new(&editor.path));
        let fallback = match self.app.settings_ui.prefs.indent_width {
            0 => default_indent(language),
            width => match default_indent(language) {
                IndentStyle::Tabs => IndentStyle::Tabs,
                IndentStyle::Spaces(_) => IndentStyle::Spaces(usize::from(width)),
            },
        };
        let style = IndentStyle::detect(&editor.text, fallback);
        let options = self.code.tools.vim.options_mut();
        options.expandtab = style != IndentStyle::Tabs;
        options.shiftwidth = style.width(options.tabstop);
        if let IndentStyle::Spaces(width) = style {
            options.tabstop = width.max(2);
        }
        self.code.tools.indent = style;
    }

    /// Note an edit: after a pause the next typing starts a new undo step.
    pub(super) fn note_edit_time(&mut self) {
        let now = self.store.clock.now();
        if let Some(last) = self.code.tools.last_edit
            && now.saturating_duration_since(last) > UNDO_PAUSE
            && let Some(editor) = self.code.editor.as_mut()
        {
            editor.history.break_run();
        }
        self.code.tools.last_edit = Some(now);
    }

    /// Cmd+/: comment or uncomment the selected lines (the caret's line without a selection).
    pub(crate) fn toggle_comment(&mut self) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let language = language_id_for_path(Path::new(&editor.path));
        let Some(leader) = indent::line_comment(language) else {
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.no_line_comment_syntax_for_language_files",
                &[(
                    "language",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&language)),
                )],
            ));
            return;
        };
        let text = &editor.text;
        let (a, b) = match editor.anchor {
            Some(anchor) => (anchor.min(editor.cursor), anchor.max(editor.cursor)),
            None => (editor.cursor, editor.cursor),
        };
        // A selection that ends at the start of a line does not include that line.
        let b = if b > a && text.as_bytes().get(b - 1) == Some(&b'\n') {
            b - 1
        } else {
            b
        };
        let start = boundary::line_start(text, a);
        let end = boundary::line_end(text, b);
        let block = text[start..end].to_owned();
        let new = indent::toggle_comment(&block, leader);
        if new == block {
            return;
        }
        let selecting = editor.anchor.is_some();
        let caret = editor.cursor;
        let delta = new.len() as isize - block.len() as isize;
        self.replace_range(start..end, &new);
        let new_len = new.len();
        if self.code.vim_mode {
            if let Some(editor) = self.code.editor.as_mut() {
                editor.cursor = (caret as isize + delta)
                    .clamp(start as isize, (start + new_len) as isize)
                    as usize;
            }
        } else if selecting {
            self.edit_buffer(|field| field.select(start..start + new_len));
        } else {
            self.edit_buffer(|field| {
                field.move_to(
                    (caret as isize + delta).clamp(start as isize, (start + new_len) as isize)
                        as usize,
                    false,
                )
            });
        }
        self.status = StatusMessage::from(if new.contains(&format!("{leader} ")) {
            lumen_i18n::tr("state.msg.commented_lines")
        } else {
            lumen_i18n::tr("state.msg.uncommented_lines")
        });
    }

    /// Compare the open file with the disk (about once a second). A clean buffer follows the file;
    /// a dirty one asks before anything can be overwritten.
    pub(crate) fn poll_editor_disk(&mut self) -> bool {
        let now = self.store.clock.now();
        if self.code.editor.is_none() && self.preview.viewer.is_none() {
            return false;
        }
        if self
            .code
            .tools
            .disk_checked
            .is_some_and(|last| now.saturating_duration_since(last) < DISK_POLL)
        {
            return false;
        }
        self.code.tools.disk_checked = Some(now);
        if self.code.tools.prompt.is_some() {
            return false;
        }
        if self.code.editor.is_none() {
            return self.sync_viewer_disk();
        }
        let Some(editor) = self.code.editor.as_ref() else {
            return false;
        };
        // A dirty buffer whose conflict was already shown (and kept) stays quiet until a save,
        // reload or overwrite settles it; the banner must not come back every second.
        if editor.dirty && editor.conflict {
            return false;
        }
        if !editor.changed_on_disk(&self.ws.cwd) {
            return false;
        }
        if editor.dirty {
            if let Some(editor) = self.code.editor.as_mut() {
                editor.conflict = true;
            }
            let Some(editor) = self.code.editor.as_ref() else {
                return false;
            };
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.arg0_changed_on_disk_overwrite_or_reload",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(editor.path))),
                )],
            ));
            self.code.tools.prompt = Some(EditPrompt::Conflict);
        } else {
            self.reload_editor();
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.arg0_changed_on_disk_reloaded",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                        &(self
                            .code
                            .editor
                            .as_ref()
                            .map_or("file", |e| e.path.as_str())),
                    )),
                )],
            ));
        }
        true
    }

    /// Follow disk changes for a clean read-only viewer: the content is replaced in place.
    fn sync_viewer_disk(&mut self) -> bool {
        if self.viewer_pdf_active() {
            return self.sync_pdf_disk();
        }
        if self.viewer_media_active() {
            return false;
        }
        let Some(viewer) = self.preview.viewer.as_ref() else {
            self.code.tools.viewer_disk = None;
            return false;
        };
        let path = viewer.path.clone();
        let size = viewer.size;
        let full = if Path::new(&path).is_absolute() {
            PathBuf::from(&path)
        } else {
            self.ws.cwd.join(&path)
        };
        let Ok(meta) = fs::metadata(&full) else {
            return false;
        };
        let mtime = meta.modified().ok();
        let first = match &self.code.tools.viewer_disk {
            Some(prev) if prev.0 == path => {
                if prev.1 == meta.len() && prev.2 == mtime {
                    return false;
                }
                false
            }
            _ => true,
        };
        self.code.tools.viewer_disk = Some((path.clone(), meta.len(), mtime));
        if first && meta.len() == size {
            return false;
        }
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            return false;
        };
        let result = crate::files::read_file_job(root, full, path.clone(), 0);
        if result.error.is_some() {
            return false;
        }
        self.replace_viewer_content(result);
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.arg0_changed_on_disk_reloaded",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
            )],
        ));
        true
    }

    /// Put what was read again in the place of what the viewer shows of the same file.
    pub(crate) fn replace_viewer_content(&mut self, result: crate::files::OpenResult) {
        let Some(viewer) = self.preview.viewer.as_mut() else {
            return;
        };
        viewer.rev = viewer.rev.wrapping_add(1);
        viewer.is_binary = result.is_binary;
        viewer.size = result.size;
        viewer.lines = std::sync::Arc::new(result.lines);
        viewer.image_png = result.image_png;
        viewer.encoding = result.encoding;
        viewer.eol = result.eol;
        viewer.truncated = result.truncated;
        viewer.search.clear();
        viewer.search_matches.clear();
        viewer.search_index = 0;
        self.refresh_split_for_active();
    }
}
