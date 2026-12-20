//! Opening files into the viewer: the read job, binary/size handling, preview, recents.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self};

use lumen_core::dock::PRIMARY_GROUP;

use super::*;
use crate::State;
use crate::editor::hex_dump;
use crate::status::StatusMessage;
use crate::types::FocusArea;

/// The viewer reads at most this many bytes of a file; the footer says so beyond it. The view
/// only lays out the rows on screen, so the cap bounds memory, not frame time.
pub(crate) const MAX_VIEW_BYTES: u64 = 8 * 1024 * 1024;

/// Bytes of a binary file the hex preview shows.
const HEX_PREVIEW_BYTES: usize = 512;

#[allow(
    clippy::too_many_lines,
    reason = "one file-open worker flow: read, classify and prepare the viewer result"
)]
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
        lines: Vec::new(),
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        error: Some(error),
    };
    let Ok(path) = fs::canonicalize(&requested) else {
        return fail(crate::i18n::tr_args(
            "state.msg.file_not_found_path",
            &[(
                "path",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&cleaned)),
            )],
        ));
    };
    if !path.starts_with(&root) {
        return fail(crate::i18n::tr_args(
            "state.msg.blocked_outside_workspace_path",
            &[(
                "path",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&cleaned)),
            )],
        ));
    }
    let relative_path = path.strip_prefix(&root).unwrap_or(&path);
    if path
        .file_name()
        .is_some_and(|name| is_secret_component(&name.to_string_lossy()))
    {
        return fail(crate::i18n::tr_args(
            "state.msg.blocked_secret_file_path",
            &[(
                "path",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&cleaned)),
            )],
        ));
    }
    if is_secret_path(relative_path) {
        return fail(crate::i18n::tr_args(
            "state.msg.blocked_secret_path_path",
            &[(
                "path",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&cleaned)),
            )],
        ));
    }
    let Ok(meta) = fs::metadata(&path) else {
        return fail(crate::i18n::tr_args(
            "state.msg.cannot_inspect_path",
            &[(
                "path",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&cleaned)),
            )],
        ));
    };
    if !meta.is_file() {
        return fail(crate::i18n::tr_args(
            "state.msg.not_a_file_path",
            &[(
                "path",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&cleaned)),
            )],
        ));
    }
    let mut bytes = Vec::new();
    match fs::File::open(&path)
        .and_then(|file| file.take(MAX_VIEW_BYTES + 1).read_to_end(&mut bytes))
    {
        Ok(_) => {}
        Err(err) => {
            return fail(crate::i18n::tr_args(
                "state.msg.cannot_read_path_err",
                &[
                    (
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&cleaned)),
                    ),
                    (
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    ),
                ],
            ));
        }
    }
    let truncated = bytes.len() as u64 > MAX_VIEW_BYTES;
    if truncated {
        bytes.truncate(MAX_VIEW_BYTES as usize);
    }
    let display_path = path
        .strip_prefix(&root)
        .map(|p| p.to_string_lossy().into_owned())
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
                    "jpg" | "jpeg" | "jpe" | "gif" | "webp"
                )
            })
        && lumen_editor::image_info::image_metadata(&bytes).is_some();
    let is_image = is_png || is_other_image;
    let decoded = if is_image {
        None
    } else {
        decode_viewer_text(&bytes, truncated)
    };
    let is_binary = decoded.is_none();
    // A hex preview shows the head of the file only: say so for any file longer than it.
    let truncated = truncated || (is_binary && !is_image && bytes.len() > HEX_PREVIEW_BYTES);
    let (lines, encoding, eol) = match decoded {
        Some(decoded) => {
            let lines = decoded.text.lines().map(str::to_owned).collect();
            (
                lines,
                Some(decoded.encoding.label()),
                Some(decoded.eol.label()),
            )
        }
        None => (
            hex_dump(&bytes[..bytes.len().min(HEX_PREVIEW_BYTES)]),
            None,
            None,
        ),
    };
    let image_png = if is_image { Some(bytes) } else { None };
    OpenResult {
        seq,
        path: display_path,
        is_binary,
        size: meta.len(),
        lines,
        image_png,
        encoding,
        eol,
        truncated,
        error: None,
    }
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

impl State {
    /// Rescan only the directory that holds workspace file `rel` (a file just created or
    /// removed there). Expansions, other directories and the scroll stay as they are; a
    /// directory the tree has not listed yet needs nothing, it lists itself when opened.
    pub(crate) fn refresh_dir_of(&mut self, rel: &str) {
        let rel = rel.trim_matches('/');
        let parent = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
        if !parent.is_empty() && !self.tree.dir_children.contains_key(parent) {
            return;
        }
        let Ok(root) = fs::canonicalize(&self.cwd) else {
            return;
        };
        // A scan already in flight may have read the directory before the write: ask again.
        self.tree.loading_dirs.remove(parent);
        self.request_dir_scan(root, parent.to_owned());
    }
    /// Select a 1-based line in the buffer switched to for an existing tab request.
    fn apply_line_hint(&mut self, line_hint: Option<usize>) {
        let Some(line) = line_hint else {
            return;
        };
        let selected = line.saturating_sub(1);
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.selected_line = Some(selected);
        }
        if self.edit_mode
            && let Some(editor) = self.editor.as_ref()
        {
            let at = lumen_editor::lsp::position_to_offset(
                &editor.text,
                u32::try_from(selected).unwrap_or(u32::MAX),
                0,
                self.tools.lsp_encoding,
            );
            self.set_caret(at);
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one file-open entry point: resolve path, classify and route to a tab"
    )]
    pub fn open_file(&mut self, raw_path: &str) {
        let preview_intent = std::mem::take(&mut self.tools.tabs.open_preview)
            && self.settings_ui.prefs.preview_tabs;
        let mut base = raw_path
            .trim()
            .trim_matches(['"', '\'', '(', ')', '`'])
            .trim_start_matches("./")
            .to_owned();
        if base.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.empty_file_path"));
            return;
        }
        self.note_feature("editor");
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
        let cleaned = base.as_str();
        if cleaned.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.empty_file_path"));
            return;
        }
        if let Some(index) = self.editor_tab_for_request(cleaned) {
            self.switch_editor_tab(index);
            // A link that opened an already-visible document still answers the click: tint the
            // editor view for 1.2 s.
            self.editor_reveal_flash = Some(self.editor_reveal_flash.unwrap_or(0).wrapping_add(1));
            if !preview_intent {
                self.make_editor_tab_permanent(index);
            }
            self.apply_line_hint(line_hint);
            if let Some(path) = self.viewer.as_ref().map(|viewer| viewer.path.clone()) {
                self.show_editor_centre(&path);
            }
            self.after_file_shown();
            return;
        }
        if let Some(editor) = self.editor.as_ref().filter(|editor| editor.dirty) {
            let editor_full = if Path::new(&editor.path).is_absolute() {
                PathBuf::from(&editor.path)
            } else {
                self.cwd.join(&editor.path)
            };
            let target_full = if Path::new(cleaned).is_absolute() {
                PathBuf::from(cleaned)
            } else {
                self.cwd.join(cleaned)
            };
            let same_file = editor.path == cleaned
                || (fs::canonicalize(&editor_full).ok().is_some()
                    && fs::canonicalize(&editor_full).ok() == fs::canonicalize(&target_full).ok());
            if !same_file {
                let raw = match line_hint {
                    Some(line) => format!("{cleaned}#L{line}"),
                    None => cleaned.to_owned(),
                };
                self.guard_unsaved(crate::editor::PendingAction::Open(raw));
                return;
            }
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.editing_arg0_unsaved_save_or_reload_to_refresh",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(editor.path))),
                )],
            ));
            return;
        }
        self.tree.pending_open_line = line_hint;
        // A line hint scrolls once the file is read: the row of a line depends on how the lines
        // above it wrap, which the open result's text tells (`show_opened_file`).
        self.restore_scroll = None;
        let Ok(root) = fs::canonicalize(&self.cwd) else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.workspace_unavailable"));
            return;
        };
        let requested = if Path::new(cleaned).is_absolute() {
            PathBuf::from(cleaned)
        } else {
            root.join(cleaned)
        };
        if self.tree.open_tx.is_none() || self.tree.open_rx.is_none() {
            let (tx, rx) = mpsc::channel();
            self.tree.open_tx = Some(tx);
            self.tree.open_rx = Some(rx);
        }
        let Some(tx) = self.tree.open_tx.clone() else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.file_reader_unavailable"));
            return;
        };
        self.tree.open_seq = self.tree.open_seq.saturating_add(1);
        let seq = self.tree.open_seq;
        self.tree.pending_open += 1;
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.opening_arg0",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(path_label(cleaned)))),
            )],
        ));
        self.tools.tabs.pending_preview_intent = preview_intent;
        let cleaned_owned = cleaned.to_owned();
        let language = crate::i18n::current();
        std::thread::spawn(move || {
            crate::i18n::set_current(language);
            let _ = tx.send(read_file_job(root, requested, cleaned_owned, seq));
        });
    }
}

impl State {
    pub fn toggle_viewer_preview(&mut self) {
        let Some(viewer) = self.viewer.as_ref() else {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.no_open_file"));
            return;
        };
        let markdown = viewer.path.to_lowercase().ends_with(".md")
            || viewer.path.to_lowercase().ends_with(".markdown");
        if !markdown || viewer.is_binary {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.preview_is_available_for_markdown_files",
            ));
            return;
        }
        self.viewer_preview = !self.viewer_preview;
        if self.viewer_preview {
            self.viewer_split_preview = false;
        }
        self.viewer_scroll = 0.0;
        self.status = StatusMessage::from(if self.viewer_preview {
            crate::i18n::tr("state.msg.markdown_preview")
        } else {
            crate::i18n::tr("state.msg.source_view")
        });
    }

    /// Toggle the Markdown split preview: source on the left, rendered page on the right.
    pub fn toggle_viewer_split_preview(&mut self) {
        let Some(viewer) = self.viewer.as_ref() else {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.no_open_file"));
            return;
        };
        let markdown = viewer.path.to_lowercase().ends_with(".md")
            || viewer.path.to_lowercase().ends_with(".markdown");
        if !markdown || viewer.is_binary {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.preview_is_available_for_markdown_files",
            ));
            return;
        }
        self.viewer_split_preview = !self.viewer_split_preview;
        if self.viewer_split_preview {
            self.viewer_preview = false;
        }
        self.viewer_scroll = 0.0;
        self.status = StatusMessage::info(if self.viewer_split_preview {
            crate::i18n::tr("state.msg.markdown_split_preview")
        } else {
            crate::i18n::tr("state.msg.source_view")
        });
    }

    /// Select the source view (closing rendered and split previews).
    pub fn show_viewer_source(&mut self) {
        self.viewer_preview = false;
        self.viewer_split_preview = false;
        self.viewer_scroll = 0.0;
    }
}

impl State {
    pub fn files_loading(&self) -> bool {
        self.tree.pending_scans > 0
    }

    pub fn close_viewer(&mut self) {
        if self.guard_close_viewer() {
            return;
        }
        self.viewer = None;
        self.viewer_scroll = 0.0;
        self.viewer_split_preview = false;
        self.reset_editor_tabs();
        if self.inspector_open {
            self.set_focus(FocusArea::Files);
            self.set_focused_group(PRIMARY_GROUP);
        }
        self.save();
    }

    pub fn viewer_content(&self) -> String {
        self.viewer
            .as_ref()
            .map(|viewer| viewer.lines.join("\n"))
            .unwrap_or_default()
    }

    pub(crate) fn remember_file(&mut self, path: &str) {
        self.recent_files.retain(|entry| entry != path);
        self.recent_files.insert(0, path.to_owned());
        self.recent_files.truncate(RECENT_FILES_MAX);
    }

    pub fn attach_dropped_path(&mut self, path: &Path) {
        if self.terminal_drop_path(path) {
            return;
        }
        let display = fs::canonicalize(path)
            .ok()
            .map(|canonical| {
                canonical
                    .strip_prefix(fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone()))
                    .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| canonical.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        // Dropping a file on the file pane or file viewer opens it there, as in an editor;
        // dropping on the chat keeps attaching it as an @mention.
        if self.inspector_open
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
        if !self.draft.is_empty() && !self.draft.ends_with(char::is_whitespace) {
            self.draft.push(' ');
        }
        self.draft.push('@');
        self.draft.push_str(&display);
        self.draft.push(' ');
        self.cursor = self.draft.len();
        self.set_focus(FocusArea::Chat);
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.attached_arg0",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(path_label(&display)))),
            )],
        ));
        self.mark_dirty();
    }

    pub fn select_viewer_line(&mut self, line: usize) {
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.selected_line = Some(line);
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.arg0_arg1_selected_note_text_to_send_feedback",
                &[
                    (
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(viewer.path))),
                    ),
                    (
                        "arg1",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(line + 1))),
                    ),
                ],
            ));
        }
    }
}

#[cfg(test)]
mod split_preview_tests {
    use super::*;

    fn markdown_state() -> State {
        let dir = std::env::temp_dir().join(format!(
            "lumen-split-preview-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        fs::create_dir_all(&dir).ok();
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.cwd = dir;
        state.viewer = Some(crate::types::ViewerState {
            rev: 0,
            path: "guide.md".into(),
            is_binary: false,
            size: 24,
            lines: vec!["# Guide".into(), "Body".into()],
            image_png: None,
            encoding: Some("UTF-8"),
            eol: Some("LF"),
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        state
    }

    #[test]
    fn split_preview_toggles_and_is_exclusive_with_rendered_preview() {
        let mut state = markdown_state();
        state.toggle_viewer_split_preview();
        assert!(state.inspector().viewer_split_preview);
        assert!(!state.inspector().viewer_preview);
        // Turning rendered preview on turns split off.
        state.toggle_viewer_preview();
        assert!(state.inspector().viewer_preview);
        assert!(!state.inspector().viewer_split_preview);
        // Source clears both.
        state.toggle_viewer_split_preview();
        state.show_viewer_source();
        assert!(!state.inspector().viewer_preview);
        assert!(!state.inspector().viewer_split_preview);
        // Non-markdown files refuse split preview with an explanatory status.
        if let Some(viewer) = state.viewer.as_mut() {
            viewer.path = "code.rs".into();
        }
        state.toggle_viewer_split_preview();
        assert!(!state.inspector().viewer_split_preview);
        assert!(state.status.to_string().to_lowercase().contains("preview"));
        let _ = fs::remove_dir_all(&state.cwd);
    }
}
