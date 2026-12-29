//! Vim mode in the editor: keys become [`VimKey`]s, the engine edits the buffer, and what only the
//! app can do (`:w`, `:q`, `:e`, scrolling) comes back as events.

use lumen_input::{Chord, ChordKey, KeyInput};

use lumen_core::textfield::code;
use lumen_editor::vim::{Buffer, Mode, ScrollTo, ViewInfo, VimEvent, VimHost, VimKey};

use super::*;
use crate::State;
use crate::clipboard::Clipboard;
use crate::status::StatusMessage;

/// The engine's window onto the app: the clipboard seam and the visible rows.
struct Host<'a> {
    clipboard: &'a dyn Clipboard,
    /// The workspace `:read` and `:write` stay inside.
    cwd: &'a Path,
    /// The open file, as the workspace names it.
    file: String,
    view: ViewInfo,
    /// Longest wrapped row of the view, in characters; 0 while the width is unknown.
    max_chars: usize,
}

impl VimHost for Host<'_> {
    fn read_clipboard(&mut self) -> Option<String> {
        self.clipboard.text()
    }

    fn write_clipboard(&mut self, text: &str) -> bool {
        self.clipboard.set_text(text)
    }

    fn view(&self) -> ViewInfo {
        self.view
    }

    fn file_name(&mut self) -> Option<String> {
        (!self.file.is_empty()).then(|| self.file.clone())
    }

    fn read_file(&mut self, path: &str) -> Result<String, String> {
        let target = confine(self.cwd, path).map_err(|why| {
            crate::i18n::tr_args(
                "state.msg.e484_can_t_open_file_path_why",
                &[
                    (
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    ),
                    (
                        "why",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(crate::i18n::tr(why)))),
                    ),
                ],
            )
        })?;
        let bytes = std::fs::read(&target).map_err(|error| {
            crate::i18n::tr_args(
                "state.msg.e484_can_t_open_file_path_error",
                &[
                    (
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    ),
                    (
                        "error",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&error)),
                    ),
                ],
            )
        })?;
        if bytes.len() > MAX_READ_BYTES {
            return Err(crate::i18n::tr_args(
                "state.msg.e484_can_t_open_file_path_over_8_mib",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                )],
            ));
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn write_file(
        &mut self,
        path: &str,
        text: &str,
        append: bool,
        force: bool,
    ) -> Result<String, String> {
        use std::io::Write as _;
        let target = confine(self.cwd, path).map_err(|why| {
            crate::i18n::tr_args(
                "state.msg.e212_can_t_write_path_w_only_writes_inside_the_workspace_why",
                &[
                    (
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    ),
                    (
                        "why",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(crate::i18n::tr(why)))),
                    ),
                ],
            )
        })?;
        if target.is_dir() {
            return Err(crate::i18n::tr_args(
                "state.msg.e502_path_is_a_directory",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                )],
            ));
        }
        let exists = target.exists();
        if exists && !append && !force {
            return Err(crate::i18n::tr("state.msg.e13_file_exists_add_to_override"));
        }
        if append && !exists && !force {
            return Err(crate::i18n::tr(
                "state.msg.e212_can_t_open_file_for_writing",
            ));
        }
        let mut options = std::fs::OpenOptions::new();
        options.create(true).write(true);
        if append {
            options.append(true);
        } else {
            options.truncate(true);
        }
        options
            .open(&target)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .map_err(|err| {
                crate::i18n::tr_args(
                    "state.msg.e212_can_t_open_file_for_writing_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                )
            })?;
        let lines = text.lines().count();
        Ok(crate::i18n::tr_args(
            "state.msg.path_lines_l_bytes_b_action",
            &[
                (
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                ),
                (
                    "lines",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&lines)),
                ),
                (
                    "bytes",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(text.len()))),
                ),
                (
                    "action",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                        &(if append {
                            crate::i18n::tr("state.msg.appended")
                        } else {
                            crate::i18n::tr("state.msg.written")
                        }),
                    )),
                ),
            ],
        ))
    }

    fn line_rows(&self, text: &str) -> usize {
        if self.max_chars == 0 {
            return 1;
        }
        code::wrap_code_line_count_with(text, self.max_chars, &mut Vec::new()).max(1)
    }
}

/// Most a `:read` takes from a file.
const MAX_READ_BYTES: usize = 8 * 1024 * 1024;

/// `path` under `cwd`, refusing anything that leaves it (absolute paths elsewhere, `..`).
fn confine(cwd: &Path, path: &str) -> Result<PathBuf, &'static str> {
    use std::path::Component;
    let path = path.trim().trim_matches(['"', '\'']);
    if path.is_empty() {
        return Err("state.msg.no_file_name");
    }
    let given = Path::new(path);
    if given
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err("state.msg.leaves_the_workspace");
    }
    let target = if given.is_absolute() {
        given.to_path_buf()
    } else {
        cwd.join(given)
    };
    let root = lumen_common::paths::canonicalize(cwd).or(Err("state.msg.no_workspace"))?;
    // The folder must exist and sit inside the workspace; the file itself may be new.
    let folder = target.parent().unwrap_or(cwd);
    let folder = lumen_common::paths::canonicalize(folder).or(Err("state.msg.no_such_folder"))?;
    if folder.starts_with(&root) {
        Ok(target)
    } else {
        Err("state.msg.outside_the_workspace")
    }
}

impl State {
    /// Longest wrapped row of the editor view, in characters: what the view reported to the line
    /// index, else what the inspector's width allows (the editor lives there); 0 when neither is
    /// known, and every line then counts as one row.
    fn vim_wrap_chars(&self) -> usize {
        let known = self.code.tools.metrics.borrow().max_chars();
        if known > 0 {
            return known;
        }
        let width = self.viewer_pane_width();
        if width > 0.0 {
            code::max_chars_for(width)
        } else {
            0
        }
    }

    /// Height of the editor text area, in pixels (as `ensure_editor_caret_visible` measures it).
    fn vim_text_height(&self) -> f32 {
        (self.layout.viewport.1
            - lumen_core::layout::APP_HEADER_H
            - self.status_bar_h()
            - 75.0
            - 16.0
            - 6.0
            - self.editor_chrome_height())
        .max(80.0)
    }

    /// Bring the wrapped-row index up to date with the buffer and the wrap width.
    fn vim_sync_metrics(&self, max_chars: usize) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let mut metrics = self.code.tools.metrics.borrow_mut();
        if metrics.editor_rev() != Some(self.code.tools.text_rev)
            || metrics.max_chars() != max_chars
        {
            metrics.rebuild_from_text(self.code.tools.text_rev, &editor.text, max_chars);
        }
    }

    /// The logical line that owns screen row `row`, from the wrapped-row index.
    fn vim_line_at_row(&self, row: usize) -> usize {
        let metrics = self.code.tools.metrics.borrow();
        // Every line holds a row at least, so no line index passes the row count.
        let mut low = 0;
        let mut high = metrics.row_of_line(usize::MAX);
        while low < high {
            let mid = (low + high).div_ceil(2);
            if metrics.row_of_line(mid) <= row {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        low
    }

    /// Closed folds of the open buffer as (first line, last line), 0-based: each folds into one
    /// row in the view. Vim uses its manual folds; every other mode folds indentation blocks.
    pub fn editor_folds(&self) -> Vec<(usize, usize)> {
        if self.code.edit_mode && self.code.vim_mode {
            let Some(editor) = self.code.editor.as_ref() else {
                return Vec::new();
            };
            return self.code.tools.vim_marks.closed_folds(&editor.text);
        }
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return Vec::new();
        };
        if self.code.tools.fold_path != viewer.path || self.code.tools.folded_lines.is_empty() {
            return Vec::new();
        }
        let mut closed: Vec<(usize, usize)> = self
            .editor_fold_ranges()
            .into_iter()
            .filter(|(first, _)| self.code.tools.folded_lines.contains(first))
            .collect();
        closed.sort_by_key(|(first, _)| *first);
        // Nested closed folds inside an already closed outer fold are hidden by it; the row
        // index subtracts only the outermost hidden ranges.
        let mut outer: Vec<(usize, usize)> = Vec::with_capacity(closed.len());
        for (first, last) in closed {
            if outer.last().is_none_or(|(_, end)| first > *end) {
                outer.push((first, last));
            }
        }
        outer
    }

    /// The window the engine sees: the first logical line whose rows are on screen and how many
    /// screen rows fit. Wrapped lines take several rows, as the view draws them.
    fn vim_view(&self) -> (ViewInfo, usize) {
        let max_chars = self.vim_wrap_chars();
        let row_h = self.editor_row_height();
        let first_row = (self.preview.viewer_scroll.max(0.0) / row_h).ceil();
        // The row cut off at the top does not count as visible.
        let hidden = first_row * row_h - self.preview.viewer_scroll.max(0.0);
        let rows = (((self.vim_text_height() - hidden) / row_h).floor() as usize).max(2);
        let first_row = first_row as usize;
        let top = if max_chars == 0 {
            first_row
        } else {
            self.vim_sync_metrics(max_chars);
            self.vim_line_at_row(first_row)
        };
        (ViewInfo { top, rows }, max_chars)
    }

    /// Run `f` on the editor buffer lent to the engine, then put text, cursor and marks back and
    /// refresh everything that depends on them. `None` without an editor.
    pub(super) fn with_vim<R>(
        &mut self,
        f: impl FnOnce(&mut lumen_editor::vim::Vim, &mut Buffer, &mut dyn VimHost) -> R,
    ) -> Option<(R, bool)> {
        let (view, max_chars) = self.vim_view();
        let editor = self.code.editor.as_mut()?;
        let file = editor.path.clone();
        let mut buf = Buffer::from_parts(
            std::mem::take(&mut editor.text),
            editor.cursor,
            std::mem::take(&mut self.code.tools.vim_marks),
        );
        buf.history = std::mem::take(&mut editor.history);
        let out = {
            let mut host = Host {
                clipboard: &*self.host.clipboard,
                cwd: &self.ws.cwd,
                file,
                view,
                max_chars,
            };
            f(&mut self.code.tools.vim, &mut buf, &mut host)
        };
        let changed = buf.revision() != 0;
        editor.history = std::mem::take(&mut buf.history);
        let (text, cursor, marks) = buf.into_parts();
        editor.text = text;
        editor.cursor = cursor.min(editor.text.len());
        editor.anchor = None;
        self.code.tools.vim_marks = marks;
        if changed {
            editor.dirty = editor.text != editor.original_text;
            // Extra cursors left from the plain editor no longer point anywhere.
            self.code.tools.multi.clear();
        }
        self.sync_editor_view(changed);
        self.ensure_editor_caret_visible();
        Some((out, changed))
    }

    /// One key through the engine; the events it raises are carried out.
    pub(super) fn apply_vim_key(&mut self, key: VimKey) -> bool {
        let Some((events, _)) = self.with_vim(|vim, buf, host| vim.key(key, buf, host)) else {
            return false;
        };
        self.after_vim(events);
        if self.code.tools.vim.mode() == Mode::Insert {
            match key {
                VimKey::Char(ch) => self.lsp_after_typing(Some(ch)),
                VimKey::Backspace => self.lsp_after_typing(None),
                _ => {}
            }
        } else {
            self.code.tools.completion = None;
        }
        true
    }

    pub(super) fn after_vim(&mut self, events: Vec<VimEvent>) {
        self.code.tools.vim_message = self.code.tools.vim.take_message();
        for event in events {
            self.vim_event(event);
        }
        self.vim_status();
    }

    /// The status line while the editor is open in vim mode: file, state, mode, then whatever the
    /// engine wants said (`3 fewer lines`, `E486: ...`).
    fn vim_status(&mut self) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let file = path_label(&editor.path);
        let mut line = if editor.dirty {
            crate::i18n::tr_args(
                "state.msg.editing_path_unsaved",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&file)),
                )],
            )
        } else {
            crate::i18n::tr_args(
                "state.msg.editing_path",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&file)),
                )],
            )
        };
        line.push_str(&format!(" · {}", self.code.tools.vim.mode_label()));
        if let Some(message) = &self.code.tools.vim_message {
            line.push_str(&format!(" · {message}"));
        }
        self.status = StatusMessage::from(line);
    }

    fn vim_event(&mut self, event: VimEvent) {
        match event {
            VimEvent::Write { path: None, force } => self.save_editor(force),
            VimEvent::Write {
                path: Some(path),
                force,
            } => self.vim_write_to(&path, force),
            VimEvent::WriteQuit => {
                self.code.tools.after_save = Some(PendingAction::LeaveEdit);
                self.save_editor(false);
            }
            VimEvent::Quit { force: true } => {
                self.discard_editor();
            }
            VimEvent::Quit { force: false } => {
                if self.code.editor.as_ref().is_some_and(|editor| editor.dirty) {
                    self.code.tools.vim_message =
                        Some("E37: No write since last change (add ! to override)".into());
                } else {
                    self.exit_edit_mode();
                }
            }
            VimEvent::Edit {
                path: None,
                force: true,
            } => self.reload_editor(),
            VimEvent::Edit {
                path: None,
                force: false,
            } => {
                if self.code.editor.as_ref().is_some_and(|editor| editor.dirty) {
                    self.code.tools.vim_message =
                        Some("E37: No write since last change (add ! to override)".into());
                }
            }
            VimEvent::Edit {
                path: Some(path),
                force,
            } => {
                if force {
                    self.discard_editor();
                    self.open_file(&path);
                } else if self.code.editor.as_ref().is_some_and(|editor| editor.dirty) {
                    self.code.tools.vim_message =
                        Some("E37: No write since last change (add ! to override)".into());
                } else {
                    self.exit_edit_mode();
                    self.open_file(&path);
                }
            }
            VimEvent::Scroll(target) => self.scroll_caret_to(target),
        }
    }

    /// Screen row of the caret: wrapped rows above its line plus its row inside the line.
    fn vim_caret_row(&self, max_chars: usize) -> usize {
        let Some(editor) = self.code.editor.as_ref() else {
            return 0;
        };
        let caret = boundary::floor(&editor.text, editor.cursor);
        let line = boundary::line_of(&editor.text, caret);
        if max_chars == 0 {
            return line;
        }
        self.vim_sync_metrics(max_chars);
        let line_start = editor.text[..caret].rfind('\n').map_or(0, |at| at + 1);
        let line_end = editor.text[caret..]
            .find('\n')
            .map_or(editor.text.len(), |at| caret + at);
        let text = &editor.text[line_start..line_end];
        let text = text.strip_suffix('\r').unwrap_or(text);
        let col = editor.text[line_start..caret].chars().count();
        let within = code::wrap_code_ranges(text, max_chars)
            .iter()
            .position(|&(start, end)| {
                col >= start && col <= end && (col < end || end == text.chars().count())
            })
            .unwrap_or(0);
        self.code.tools.metrics.borrow().row_of_line(line) + within
    }

    /// `zz` / `zt` / `zb`: put the caret's row in the middle, at the top or at the bottom of the
    /// screen rows the view shows.
    fn scroll_caret_to(&mut self, target: ScrollTo) {
        if self.code.editor.is_none() {
            return;
        }
        let (view, max_chars) = self.vim_view();
        let rows = view.rows as f32;
        let row_h = self.editor_row_height();
        let top = self.vim_caret_row(max_chars) as f32 * row_h;
        self.preview.viewer_scroll = match target {
            ScrollTo::Top => top,
            ScrollTo::Center => top - (rows * row_h - row_h) / 2.0,
            ScrollTo::Bottom => top - (rows - 1.0) * row_h,
        }
        .max(0.0);
    }

    /// `:w <file>`: write the buffer to another file of the workspace. The open file, its path and
    /// its unsaved state stay as they are, as in Vim. Writing the open file's own path is `:w`.
    fn vim_write_to(&mut self, raw: &str, force: bool) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let path = raw.trim().trim_matches(['"', '\'']);
        let message = match editor.write_copy(&self.ws.cwd, path, force) {
            Ok((written, bytes)) => {
                let lines = editor.text.lines().count().max(1);
                let message = crate::i18n::tr_args(
                    "state.msg.path_lines_l_bytes_b_written",
                    &[
                        (
                            "path",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&written)),
                        ),
                        (
                            "lines",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&lines)),
                        ),
                        (
                            "bytes",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&bytes)),
                        ),
                    ],
                );
                // The file list does not know about a new file until its folder is rescanned.
                self.refresh_dir_of(&written);
                message
            }
            Err(err) => match err.as_str() {
                "same" => return self.save_editor(force),
                "outside" => crate::i18n::tr_args(
                    "state.msg.e212_can_t_write_path_w_file_only_writes_inside_the_workspace",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    )],
                ),
                "directory" => crate::i18n::tr_args(
                    "state.msg.e502_path_is_a_directory",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    )],
                ),
                "exists" => crate::i18n::tr("state.msg.e13_file_exists_add_to_override"),
                other => crate::i18n::tr_args(
                    "state.msg.e212_can_t_open_file_for_writing_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&other)),
                    )],
                ),
            },
        };
        self.code.tools.vim_message = Some(message);
    }

    /// Edit the buffer as one undoable step of the engine's own history.
    pub(super) fn vim_external_edit(&mut self, edit: impl FnOnce(&mut Buffer)) {
        if self
            .with_vim(|vim, buf, host| vim.external_edit(buf, host, edit))
            .is_some()
        {
            self.after_vim(Vec::new());
        }
    }

    /// Mode the engine is in (`Normal` while the editor has none).
    pub fn vim_editor_mode(&self) -> Mode {
        self.code.tools.vim.mode()
    }

    pub(super) fn handle_vim_key(&mut self, key: &KeyInput) -> bool {
        let mapped = match key {
            KeyInput::Text(text) => {
                let mut chars = text.chars();
                match (chars.next(), chars.next()) {
                    (Some(ch), None) if ch == '\n' || ch == '\r' => VimKey::Enter,
                    (Some(ch), None) => VimKey::Char(ch),
                    (Some(_), Some(_)) => return self.vim_paste(text),
                    (None, _) => return true,
                }
            }
            KeyInput::Backspace => VimKey::Backspace,
            KeyInput::Delete => VimKey::Delete,
            KeyInput::Enter | KeyInput::Newline => VimKey::Enter,
            KeyInput::Escape => {
                // Escape in Normal mode with nothing pending leaves the editor, as everywhere.
                if self.code.tools.vim.mode() == Mode::Normal
                    && self.code.tools.vim.pending_keys().is_empty()
                    && self.code.tools.vim_message.is_none()
                {
                    if !self.guard_unsaved(PendingAction::LeaveEdit) {
                        self.exit_edit_mode();
                    }
                    return true;
                }
                VimKey::Escape
            }
            KeyInput::Tab => VimKey::Tab,
            KeyInput::BackTab => {
                self.code.tools.vim_message =
                    Some(crate::i18n::tr("state.msg.outdent_with_in_normal_mode"));
                self.vim_status();
                return true;
            }
            KeyInput::Left => VimKey::Left,
            KeyInput::Right => VimKey::Right,
            KeyInput::Up => VimKey::Up,
            KeyInput::Down => VimKey::Down,
            KeyInput::Home => VimKey::Home,
            KeyInput::End => VimKey::End,
            KeyInput::PageUp => VimKey::PageUp,
            KeyInput::PageDown => VimKey::PageDown,
            KeyInput::Preedit(_) => return true,
            _ => return false,
        };
        self.apply_vim_key(mapped)
    }

    /// Pasted or IME-committed text: typed in Insert mode, put before the cursor in Normal mode.
    fn vim_paste(&mut self, text: &str) -> bool {
        let Some((_, _)) = self.with_vim(|vim, buf, host| vim.paste_text(text, buf, host)) else {
            return false;
        };
        self.after_vim(Vec::new());
        true
    }

    /// Undo / redo (Cmd+Z, Cmd+Shift+Z) through the engine's own history.
    pub(super) fn vim_undo_redo(&mut self, redo: bool) {
        let Some(_) = self.with_vim(|vim, buf, host| vim.undo_redo(redo, buf, host)) else {
            return;
        };
        self.after_vim(Vec::new());
    }

    /// Chords that mean something to Vim: redo, visual block, half-page and page scroll.
    pub(super) fn vim_chord(&mut self, chord: Chord) -> bool {
        let mods = chord.mods;
        if mods.alt || mods.shift {
            return false;
        }
        let ChordKey::Char(ch) = chord.key else {
            return false;
        };
        let mode = self.code.tools.vim.mode();
        let in_text = matches!(mode, Mode::Insert | Mode::Replace | Mode::Command(_));
        let wanted = match ch {
            'r' => !matches!(mode, Mode::Command(_)),
            'v' | 'd' | 'u' | 'e' | 'y' => !in_text,
            // Ctrl-F / Ctrl-B page; Cmd+F is Find and Cmd+B stays the app's.
            'f' | 'b' => !in_text && !mods.cmd,
            _ => false,
        };
        wanted && self.apply_vim_key(VimKey::Ctrl(ch))
    }
}
