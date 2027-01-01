//! One limit for the text held by the tabs of a window. Stashed tabs past it give up their text and
//! read it again from disk when they are shown.

use std::sync::Arc;
use std::time::SystemTime;

use lumen_core::textlines::TextLines;

use super::super::{editor_limit, editor_plain_lines};
use super::model::StashedBuffer;
use crate::State;
use crate::status::StatusMessage;

/// Bytes of text kept for open and stashed tabs. The tab on screen, tabs a split pane shows and
/// buffers with unsaved changes are always kept, whatever their size.
pub(crate) const TAB_TEXT_LIMIT: usize = 256 * 1024 * 1024;
/// Stashed tabs give their text up above this, which leaves room under the limit to read one file.
const KEPT_BYTES: usize = TAB_TEXT_LIMIT / 4 * 3;

/// What a file looked like on disk: its size and modification time.
pub(crate) type Stamp = (u64, Option<SystemTime>);

/// A stashed tab without its text.
#[derive(Clone, Debug)]
pub(crate) struct Dropped {
    stamp: Stamp,
    pub(crate) caret: Option<(usize, Option<usize>)>,
}

impl StashedBuffer {
    /// Bytes of text this tab holds.
    pub(crate) fn text_bytes(&self) -> usize {
        let editor = self.editor.as_ref().map_or(0, |editor| {
            editor.text.capacity() + editor.original_text.capacity() + editor.history.held_bytes()
        });
        self.viewer.lines.held_bytes() + editor
    }

    /// The caret of the buffer, kept or dropped.
    pub(crate) fn cursor(&self) -> Option<usize> {
        let dropped = self.dropped.as_ref().and_then(|dropped| dropped.caret);
        self.editor
            .as_ref()
            .map(|editor| editor.cursor)
            .or(dropped.map(|(cursor, _)| cursor))
    }

    /// Whether the tab comes back in edit mode.
    pub(crate) fn editing(&self) -> bool {
        self.edit_mode && self.cursor().is_some()
    }

    /// Whether dropping the text loses nothing that cannot be read again.
    fn disposable(&self) -> bool {
        let unsaved = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty || editor.conflict || editor.never_saved());
        !unsaved && !self.viewer.is_binary && !self.viewer.path.starts_with("git ")
    }
}

impl State {
    pub(crate) fn file_stamp(&self, path: &str) -> Option<Stamp> {
        let meta = std::fs::metadata(self.ws.cwd.join(path)).ok()?;
        meta.is_file().then(|| (meta.len(), meta.modified().ok()))
    }

    /// Bytes of text held for the open, stashed and closed tabs.
    #[must_use]
    pub fn tab_text_bytes(&self) -> usize {
        let tabs = &self.code.tools.tabs;
        let live = self
            .preview
            .viewer
            .as_ref()
            .map_or(0, |viewer| viewer.lines.held_bytes())
            + self.code.editor.as_ref().map_or(0, |editor| {
                editor.text.capacity()
                    + editor.original_text.capacity()
                    + editor.history.held_bytes()
            });
        let stashed: usize = tabs
            .slots
            .iter()
            .filter_map(|slot| slot.payload.as_ref())
            .chain(tabs.closed.iter().map(|closed| &closed.payload))
            .map(StashedBuffer::text_bytes)
            .sum();
        live + stashed
    }

    /// Drop the text of closed, then of the longest unused stashed tabs until what is held fits.
    pub(crate) fn trim_tab_text(&mut self) {
        let mut held = self.tab_text_bytes();
        if held <= KEPT_BYTES {
            return;
        }
        let shown = self.paths_in_panes();
        let recent = self.code.tools.tabs.recent_buffers.clone();
        // Oldest first: a path that is not in the recent list is older than all in it.
        let age = |path: &str| recent.iter().position(|p| p == path).unwrap_or(usize::MAX);
        let mut order: Vec<(usize, usize)> = self
            .code
            .tools
            .tabs
            .slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let payload = slot.payload.as_ref()?;
                Some((age(&payload.viewer.path), index))
            })
            .collect();
        order.sort_by_key(|(age, _)| std::cmp::Reverse(*age));
        for closed in 0..self.code.tools.tabs.closed.len() {
            if held <= KEPT_BYTES {
                return;
            }
            let path = self.code.tools.tabs.closed[closed]
                .payload
                .viewer
                .path
                .clone();
            let stamp = self.file_stamp(&path);
            held -= drop_text(&mut self.code.tools.tabs.closed[closed].payload, stamp);
        }
        for (_, index) in order {
            if held <= KEPT_BYTES {
                return;
            }
            let Some(path) = self.code.tools.tabs.slots[index]
                .payload
                .as_ref()
                .map(|payload| payload.viewer.path.clone())
            else {
                continue;
            };
            if shown.contains(&path) {
                continue;
            }
            let stamp = self.file_stamp(&path);
            if let Some(payload) = self.code.tools.tabs.slots[index].payload.as_mut() {
                held -= drop_text(payload, stamp);
            }
        }
    }

    /// Read the text of a dropped tab again. The view state survives when the file still has the
    /// size and modification time it had.
    pub(crate) fn reload_dropped(&mut self, payload: &mut StashedBuffer) {
        let Some(dropped) = payload.dropped.take() else {
            return;
        };
        let path = payload.viewer.path.clone();
        let unchanged = self.file_stamp(&path) == Some(dropped.stamp);
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            return;
        };
        let requested = root.join(&path);
        let result = crate::files::read_file_job(root, requested, path.clone(), 0);
        if let Some(error) = result.error {
            self.status = StatusMessage::from(error);
            payload.edit_mode = false;
            return;
        }
        let viewer = &mut payload.viewer;
        viewer.rev = viewer.rev.wrapping_add(1);
        viewer.is_binary = result.is_binary;
        viewer.size = result.size;
        viewer.lines = Arc::new(result.lines);
        viewer.image_png = result.image_png;
        viewer.encoding = result.encoding;
        viewer.eol = result.eol;
        viewer.truncated = result.truncated;
        if !unchanged {
            viewer.selected_line = None;
            viewer.search.clear();
            viewer.search_matches.clear();
            viewer.search_index = 0;
            payload.folded_lines.clear();
            payload.vim_marks.clear();
        }
        let Some((cursor, anchor)) = dropped.caret else {
            return;
        };
        let Ok(mut editor) = lumen_editor::editor::load(&self.ws.cwd, &path, editor_limit(&path))
        else {
            payload.edit_mode = false;
            return;
        };
        editor.cursor = editor
            .text
            .floor_char_boundary(cursor.min(editor.text.len()));
        editor.anchor = anchor.filter(|at| unchanged && editor.text.is_char_boundary(*at));
        payload.viewer.lines = Arc::new(editor_plain_lines(&editor.text));
        payload.editor = Some(editor);
    }
}

/// Empty `payload` of its text, remembering how to get it back; the bytes freed.
fn drop_text(payload: &mut StashedBuffer, stamp: Option<Stamp>) -> usize {
    // A file that is gone cannot be read again, so its text stays.
    let Some(stamp) = stamp else {
        return 0;
    };
    if payload.dropped.is_some() || !payload.disposable() {
        return 0;
    }
    let freed = payload.text_bytes();
    let caret = payload
        .editor
        .take()
        .map(|editor| (editor.cursor, editor.anchor));
    payload.viewer.lines = Arc::new(TextLines::default());
    payload.field = Default::default();
    payload.metrics = Default::default();
    payload.dropped = Some(Dropped { stamp, caret });
    freed
}
