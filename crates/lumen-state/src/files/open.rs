//! Opening files into the viewer: the read job, binary/size handling, preview, recents.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self};

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::textlines::{MAX_LINES, TextLines};
use lumen_editor::editor::{Encoding, Eol};

use super::*;
use crate::State;
use crate::editor::hex_dump;
use crate::status::StatusMessage;
use crate::types::FocusArea;
use crate::viewer_ext::source;
use lumen_common::secret_paths::{is_secret_component, is_secret_path};

/// The viewer reads at most this many bytes of a file; the footer says so beyond it. The view
/// only lays out the rows on screen, so the cap bounds memory, not frame time.
pub(crate) const MAX_VIEW_BYTES: u64 = lumen_editor::limits::EDIT_MAX_BYTES as u64;

/// Bytes of a binary file the hex preview shows.
const HEX_PREVIEW_BYTES: usize = 512;

pub(crate) fn read_file_job(
    root: PathBuf,
    requested: PathBuf,
    cleaned: String,
    seq: u64,
) -> OpenResult {
    let fail = |error: String| OpenResult {
        seq,
        path: cleaned.clone(),
        is_binary: false,
        size: 0,
        lines: Default::default(),
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        error: Some(lumen_i18n::error_text::localize(&error)),
    };
    let (path, meta) = match readable_file(&root, &requested, &cleaned) {
        Ok(found) => found,
        Err(error) => return fail(error),
    };
    let name = path.to_string_lossy();
    let (pdf, svg) = (source::is_pdf(&name), source::is_svg(&name));
    let most = if pdf {
        source::PDF_HEAD_BYTES
    } else if svg {
        source::MAX_SVG_TEXT_FILE
    } else {
        MAX_VIEW_BYTES
    };
    // Sized once: a large file must not be grown into a buffer twice its size.
    let mut bytes = Vec::with_capacity(meta.len().min(most) as usize + 1);
    match fs::File::open(&path).and_then(|file| file.take(most + 1).read_to_end(&mut bytes)) {
        Ok(_) => {}
        Err(err) => {
            return fail(lumen_i18n::tr_args(
                "state.msg.cannot_read_path_err",
                &[
                    (
                        "path",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&cleaned)),
                    ),
                    ("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err))),
                ],
            ));
        }
    }
    let truncated = bytes.len() as u64 > most;
    if truncated {
        bytes.truncate(most as usize);
    }
    let display_path = path
        .strip_prefix(&root)
        .map(crate::util::relative_text)
        .unwrap_or_else(|_| cleaned.clone());
    let is_png = !truncated
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    // JPEG, GIF and WebP carry header metadata the viewer shows; PNG is decoded and painted.
    let is_other_image = !truncated
        && !is_png
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "jpe" | "gif" | "webp" | "bmp" | "ico"
                )
            })
        && lumen_editor::image_decode::info::image_metadata(&bytes).is_some();
    let is_image = is_png || is_other_image;
    let size = meta.len();
    let mut long_binary = false;
    let mut cut = false;
    // The viewer draws a PDF; decoded as text it would be a second copy of the whole file.
    let as_text = !is_image && !pdf;
    let (lines, encoding, eol) = if as_text && !svg && is_plain_text(&bytes) {
        // The bytes read become the text: no second copy of a large file.
        let text = String::from_utf8(std::mem::take(&mut bytes)).unwrap_or_default();
        (
            TextLines::from_text(text, MAX_LINES),
            Some(Encoding::default().label()),
            Some(Eol::default().label()),
        )
    } else {
        match as_text
            .then(|| decode_viewer_text(&bytes, truncated))
            .flatten()
        {
            Some(decoded) => {
                let encoding = decoded.encoding.label();
                let eol = decoded.eol.label();
                let lines = if svg {
                    bytes = Vec::new();
                    let (lines, more) =
                        source::lines_within(&decoded.text, source::MAX_SVG_TEXT_BYTES);
                    cut = more;
                    lines
                } else {
                    TextLines::from_text(decoded.text, MAX_LINES)
                };
                (lines, Some(encoding), Some(eol))
            }
            None => {
                // A hex preview shows the head of the file only: say so for any longer file.
                long_binary = !is_image && size > HEX_PREVIEW_BYTES as u64;
                let head = &bytes[..bytes.len().min(HEX_PREVIEW_BYTES)];
                (hex_dump(head).into(), None, None)
            }
        }
    };
    let is_binary = encoding.is_none();
    let truncated = truncated || long_binary || cut || lines.is_cut();
    let image_png = if is_image { Some(bytes) } else { None };
    OpenResult {
        seq,
        path: display_path,
        is_binary,
        size,
        lines,
        image_png,
        encoding,
        eol,
        truncated: truncated || cut,
        error: None,
    }
}

/// The canonical path and metadata of a file the viewer may read, else why not.
fn readable_file(
    root: &Path,
    requested: &Path,
    cleaned: &str,
) -> Result<(PathBuf, fs::Metadata), String> {
    let Ok(path) = lumen_common::paths::canonicalize(requested) else {
        return Err(lumen_i18n::tr_args(
            "state.msg.file_not_found_path",
            &[(
                "path",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&cleaned)),
            )],
        ));
    };
    if !path.starts_with(root) && !lumen_editor::editor::in_external_root(&path) {
        return Err(lumen_i18n::tr_args(
            "state.msg.blocked_outside_workspace_path",
            &[(
                "path",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&cleaned)),
            )],
        ));
    }
    let relative_path = path.strip_prefix(root).unwrap_or(&path);
    if path
        .file_name()
        .is_some_and(|name| is_secret_component(&name.to_string_lossy()))
    {
        return Err(lumen_i18n::tr_args(
            "state.msg.blocked_secret_file_path",
            &[(
                "path",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&cleaned)),
            )],
        ));
    }
    if is_secret_path(relative_path) {
        return Err(lumen_i18n::tr_args(
            "state.msg.blocked_secret_path_path",
            &[(
                "path",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&cleaned)),
            )],
        ));
    }
    let Ok(meta) = fs::metadata(&path) else {
        return Err(lumen_i18n::tr_args(
            "state.msg.cannot_inspect_path",
            &[(
                "path",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&cleaned)),
            )],
        ));
    };
    if !meta.is_file() {
        return Err(lumen_i18n::tr_args(
            "state.msg.not_a_file_path",
            &[(
                "path",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&cleaned)),
            )],
        ));
    }
    Ok((path, meta))
}

/// UTF-8 as it is shown: no byte-order mark, no `\r` to remove, no NUL.
fn is_plain_text(bytes: &[u8]) -> bool {
    !bytes.starts_with(&[0xEF, 0xBB, 0xBF])
        && !bytes.iter().any(|byte| matches!(byte, 0 | b'\r'))
        && std::str::from_utf8(bytes).is_ok()
}

/// Decode text with BOM/UTF-16 support (the editor's decoder). A truncated file may split a
/// UTF-8 sequence or UTF-16 code unit at the byte cap: drop the incomplete tail first.
fn decode_viewer_text(bytes: &[u8], truncated: bool) -> Option<lumen_editor::editor::Decoded> {
    if let Ok(decoded) = lumen_editor::editor::decode(bytes) {
        return Some(decoded);
    }
    if !truncated {
        return None;
    }
    let utf16 = matches!(bytes, [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..]);
    if utf16 && bytes.len() > 2 {
        let trim = bytes.len() % 2;
        let extra = if trim == 0 { 2 } else { trim };
        if let Ok(decoded) = lumen_editor::editor::decode(&bytes[..bytes.len() - extra]) {
            return Some(decoded);
        }
    }
    if let Err(err) = std::str::from_utf8(bytes)
        && err.error_len().is_none()
        && err.valid_up_to() > 0
        && let Ok(decoded) = lumen_editor::editor::decode(&bytes[..err.valid_up_to()])
    {
        return Some(decoded);
    }
    None
}

/// Strip `#L12` or `:12:3` from a link, returning the line it names.
fn split_line_suffix(mut base: String) -> (String, Option<usize>) {
    let mut hash_line_hint = None;
    if let Some((prefix, suffix)) = base.rsplit_once("#L")
        && !prefix.is_empty()
    {
        let first = suffix.split('-').next().unwrap_or(suffix);
        if let Ok(line) = first.parse::<usize>()
            && line > 0
        {
            hash_line_hint = Some(line);
            base = prefix.to_owned();
        }
    }
    let mut trailing_numbers: Vec<usize> = Vec::new();
    for _ in 0..2 {
        let Some((prefix, suffix)) = base.rsplit_once(':') else {
            break;
        };
        if suffix.is_empty() || !suffix.chars().all(|ch| ch.is_ascii_digit()) {
            break;
        }
        let Ok(number) = suffix.parse::<usize>() else {
            break;
        };
        if number == 0 {
            break;
        }
        trailing_numbers.push(number);
        base = prefix.to_owned();
        if base.is_empty() {
            break;
        }
    }
    let line_hint = hash_line_hint.or(match trailing_numbers.as_slice() {
        [column] => Some(*column),
        [column, line] => {
            if *column > 0 && *line > 0 {
                Some(*line)
            } else {
                None
            }
        }
        _ => None,
    });
    (base, line_hint)
}

impl State {
    /// Rescan only the directory that holds workspace file `rel` (a file just created or
    /// removed there). Expansions, other directories and the scroll stay as they are; a
    /// directory the tree has not listed yet needs nothing, it lists itself when opened.
    pub(crate) fn refresh_dir_of(&mut self, rel: &str) {
        let rel = rel.trim_matches('/');
        let parent = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
        if !parent.is_empty() && !self.files.tree.dir_children.contains_key(parent) {
            return;
        }
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            return;
        };
        // A scan already in flight may have read the directory before the write: ask again.
        self.files.tree.loading_dirs.remove(parent);
        self.request_dir_scan(root, parent.to_owned());
    }
    /// Select a 1-based line in the buffer switched to for an existing tab request.
    fn apply_line_hint(&mut self, line_hint: Option<usize>) {
        let Some(line) = line_hint else {
            return;
        };
        let selected = line.saturating_sub(1);
        if let Some(viewer) = self.preview.viewer.as_mut() {
            viewer.selected_line = Some(selected);
        }
        if self.code.edit_mode
            && let Some(editor) = self.code.editor.as_ref()
        {
            let at = lumen_editor::lsp::position_to_offset(
                &editor.text,
                u32::try_from(selected).unwrap_or(u32::MAX),
                0,
                self.code.tools.lsp_encoding,
            );
            self.set_caret(at);
        }
    }

    pub fn open_file(&mut self, raw_path: &str) {
        self.code.tools.ext.forget_failures();
        let preview_intent = std::mem::take(&mut self.code.tools.tabs.open_preview)
            && self.app.settings_ui.prefs.preview_tabs;
        let base = raw_path
            .trim()
            .trim_matches(['"', '\'', '(', ')', '`'])
            .trim_start_matches("./")
            .to_owned();
        if base.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.empty_file_path"));
            return;
        }
        self.note_feature("editor");
        let (base, line_hint) = split_line_suffix(base);
        let cleaned = base.as_str();
        if cleaned.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.empty_file_path"));
            return;
        }
        if let Some(index) = self.editor_tab_for_request(cleaned) {
            self.switch_editor_tab(index);
            // The document was on screen already, so nothing would show that the click worked: tint the
            // editor view for 1.2 s.
            self.frame.editor_reveal_flash =
                Some(self.frame.editor_reveal_flash.unwrap_or(0).wrapping_add(1));
            if !preview_intent {
                self.make_editor_tab_permanent(index);
            }
            self.apply_line_hint(line_hint);
            if let Some(path) = self
                .preview
                .viewer
                .as_ref()
                .map(|viewer| viewer.path.clone())
            {
                self.show_editor_centre(&path);
            }
            self.after_file_shown();
            return;
        }
        if let Some(editor) = self.code.editor.as_ref().filter(|editor| editor.dirty) {
            let editor_full = if Path::new(&editor.path).is_absolute() {
                PathBuf::from(&editor.path)
            } else {
                self.ws.cwd.join(&editor.path)
            };
            let target_full = if Path::new(cleaned).is_absolute() {
                PathBuf::from(cleaned)
            } else {
                self.ws.cwd.join(cleaned)
            };
            let same_file = editor.path == cleaned
                || (lumen_common::paths::canonicalize(&editor_full)
                    .ok()
                    .is_some()
                    && lumen_common::paths::canonicalize(&editor_full).ok()
                        == lumen_common::paths::canonicalize(&target_full).ok());
            if !same_file {
                let raw = match line_hint {
                    Some(line) => format!("{cleaned}#L{line}"),
                    None => cleaned.to_owned(),
                };
                self.guard_unsaved(crate::editor::PendingAction::Open(raw));
                return;
            }
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.editing_arg0_unsaved_save_or_reload_to_refresh",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(editor.path))),
                )],
            ));
            return;
        }
        self.files.tree.pending_open_line = line_hint;
        // A line hint scrolls once the file is read: the row of a line depends on how the lines
        // above it wrap, which the open result's text tells (`show_opened_file`).
        self.ws.restore_scroll = None;
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.workspace_unavailable"));
            return;
        };
        // Registers the mirror of remote files as openable, also for restored tabs.
        let _ = self.remote_mirror_base();
        let requested = if Path::new(cleaned).is_absolute() {
            PathBuf::from(cleaned)
        } else {
            root.join(cleaned)
        };
        self.start_file_read((root, requested), cleaned, preview_intent);
    }

    /// Read the file off the main thread; the result arrives on the open channel.
    fn start_file_read(
        &mut self,
        (root, requested): (PathBuf, PathBuf),
        cleaned: &str,
        preview_intent: bool,
    ) {
        if self.files.tree.open_tx.is_none() || self.files.tree.open_rx.is_none() {
            // Unbounded: one result per file the user opens.
            let (tx, rx) = mpsc::channel();
            self.files.tree.open_tx = Some(tx);
            self.files.tree.open_rx = Some(rx);
        }
        let Some(tx) = self.files.tree.open_tx.clone() else {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.file_reader_unavailable"));
            return;
        };
        self.files.tree.open_seq = self.files.tree.open_seq.saturating_add(1);
        let seq = self.files.tree.open_seq;
        self.files.tree.pending_open += 1;
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.opening_arg0",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path_label(cleaned)))),
            )],
        ));
        self.code.tools.tabs.pending_preview_intent = preview_intent;
        let cleaned_owned = cleaned.to_owned();
        let language = lumen_i18n::current();
        std::thread::spawn(lumen_i18n::inherit(move || {
            lumen_i18n::set_current(language);
            let _ = tx.send(read_file_job(root, requested, cleaned_owned, seq));
            lumen_core::jobs::notify_completion();
        }));
    }
}

impl State {
    pub fn toggle_viewer_preview(&mut self) {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.no_open_file"));
            return;
        };
        let lower = viewer.path.to_lowercase();
        let markdown = lower.ends_with(".md") || lower.ends_with(".markdown");
        let previewable = !viewer.is_binary && (markdown || self.open_notebook().is_some());
        if !previewable {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.preview_is_available_for_markdown_files",
            ));
            return;
        }
        self.preview.toggle_rendered();
        self.status = StatusMessage::from(if self.preview.viewer_preview {
            lumen_i18n::tr("state.msg.markdown_preview")
        } else {
            lumen_i18n::tr("state.msg.source_view")
        });
    }

    /// Toggle the Markdown split preview: source on the left, rendered page on the right.
    pub fn toggle_viewer_split_preview(&mut self) {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.no_open_file"));
            return;
        };
        let markdown = viewer.path.to_lowercase().ends_with(".md")
            || viewer.path.to_lowercase().ends_with(".markdown");
        if !markdown || viewer.is_binary {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.preview_is_available_for_markdown_files",
            ));
            return;
        }
        self.preview.toggle_split();
        self.status = StatusMessage::info(if self.preview.viewer_split_preview {
            lumen_i18n::tr("state.msg.markdown_split_preview")
        } else {
            lumen_i18n::tr("state.msg.source_view")
        });
    }

    /// Select the source view (closing rendered and split previews).
    pub fn show_viewer_source(&mut self) {
        self.preview.show_source();
    }
}

impl State {
    pub fn files_loading(&self) -> bool {
        self.files.tree.pending_scans > 0
    }

    pub fn close_viewer(&mut self) {
        if self.guard_close_viewer() {
            return;
        }
        self.preview.viewer = None;
        self.preview.viewer_scroll = 0.0;
        self.preview.viewer_split_preview = false;
        self.reset_editor_tabs();
        if self.layout.inspector_open {
            self.set_focus(FocusArea::Files);
            self.set_focused_group(PRIMARY_GROUP);
        }
        self.save();
    }

    pub fn viewer_content(&self) -> String {
        self.preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.lines.join("\n"))
            .unwrap_or_default()
    }

    pub(crate) fn remember_file(&mut self, path: &str) {
        self.ws.recent_files.retain(|entry| entry != path);
        self.ws.recent_files.insert(0, path.to_owned());
        self.ws.recent_files.truncate(RECENT_FILES_MAX);
    }

    pub fn attach_dropped_path(&mut self, path: &Path) {
        if self.terminal_drop_path(path) {
            return;
        }
        let display = lumen_common::paths::canonicalize(path)
            .ok()
            .map(|canonical| {
                canonical
                    .strip_prefix(
                        lumen_common::paths::canonicalize(&self.ws.cwd)
                            .unwrap_or_else(|_| self.ws.cwd.clone()),
                    )
                    .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| canonical.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        // Dropping a file on the file pane or file viewer opens it there, as in an editor;
        // dropping on the chat keeps attaching it as an @mention.
        if self.layout.inspector_open
            && matches!(self.focus(), FocusArea::Viewer | FocusArea::Files)
            && path.is_file()
        {
            self.open_file(&display);
            return;
        }
        // Images dropped on the chat become vision attachments with composer chips.
        if lumen_provider::is_image_path(path) && self.attach_image_path(path) {
            return;
        }
        self.snapshot_draft();
        if !self.composer.draft.is_empty() && !self.composer.draft.ends_with(char::is_whitespace) {
            self.composer.draft.push(' ');
        }
        self.composer.draft.push('@');
        self.composer.draft.push_str(&display);
        self.composer.draft.push(' ');
        self.composer.caret_to_end();
        self.set_focus(FocusArea::Chat);
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.attached_arg0",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path_label(&display)))),
            )],
        ));
        self.mark_dirty();
    }

    pub fn select_viewer_line(&mut self, line: usize) {
        if let Some(viewer) = self.preview.viewer.as_mut() {
            viewer.selected_line = Some(line);
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.arg0_arg1_selected_note_text_to_send_feedback",
                &[
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(viewer.path))),
                    ),
                    (
                        "arg1",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(line + 1))),
                    ),
                ],
            ));
        }
    }
}
