//! Jupyter notebooks in the file viewer: the open `.ipynb` is shown cell by cell, from the
//! file or, while it is being edited, from the cells in the buffer.

use std::cell::RefCell;
use std::rc::Rc;

use lumen_editor::notebook::{Notebook, notebook_to_markdown};

use lumen_input::{Chord, ChordKey};

use crate::State;

/// Markdown lines of a notebook, or `None` when it cannot be converted.
type Converted = Option<Rc<lumen_core::textlines::TextLines>>;

type Parsed = Option<((u64, String), Option<Rc<Notebook>>)>;

thread_local! {
    static PARSED: RefCell<Parsed> = const { RefCell::new(None) };
    static CACHE: RefCell<Option<(u64, Converted)>> = const { RefCell::new(None) };
}

/// Whether `path` names a Jupyter notebook.
pub(crate) fn is_notebook_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".ipynb")
}

impl State {
    /// Markdown lines of the open notebook, or `None` for any other file or a notebook that
    /// cannot be converted (not nbformat 4, or cut short by the size limit).
    /// Open the editor with the caret at the first line of cell `index`.
    pub fn notebook_edit_cell(&mut self, index: usize) {
        self.enter_edit_mode();
        let Some(at) = self
            .code
            .editor
            .as_ref()
            .filter(|editor| editor.notebook.is_some())
            .map(|editor| lumen_editor::notebook::cell_offset(&editor.text, index))
        else {
            return;
        };
        self.move_caret_to(at);
    }

    /// Shift+Enter in a notebook's editor runs the cell the caret is in.
    pub(crate) fn notebook_chord(&mut self, chord: Chord) -> bool {
        let run = chord.key == ChordKey::Enter
            && chord.mods.shift
            && !chord.mods.cmd
            && !chord.mods.alt
            && self.editor_has_keys()
            && self
                .code
                .editor
                .as_ref()
                .is_some_and(|editor| editor.notebook.is_some());
        if run {
            self.notebook_run_at_caret();
        }
        run
    }

    /// The open notebook's path and cells: what the buffer holds while it is edited, else what
    /// the file holds. `None` for any other file or a notebook that cannot be read.
    #[must_use]
    pub fn open_notebook(&self) -> Option<(String, Rc<Notebook>)> {
        let viewer = self.preview.viewer.as_ref()?;
        if viewer.is_binary || !is_notebook_path(&viewer.path) {
            return None;
        }
        let edited = self
            .code
            .editor
            .as_ref()
            .filter(|editor| editor.path == viewer.path && editor.notebook.is_some());
        if edited.is_none() && viewer.truncated {
            return None;
        }
        let identity = (
            self.viewer_identity(),
            edited.map_or_else(String::new, |editor| {
                lumen_editor::editor::content_hash(&editor.text)
            }),
        );
        PARSED.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some((cached, book)) = cache.as_ref()
                && *cached == identity
            {
                return book.clone().map(|book| (viewer.path.clone(), book));
            }
            let json = edited.map_or_else(|| viewer.lines.join("\n"), |e| e.disk_text());
            let book = lumen_editor::notebook::parse(&json).map(Rc::new);
            *cache = Some((identity, book.clone()));
            book.map(|book| (viewer.path.clone(), book))
        })
    }

    #[must_use]
    pub fn viewer_notebook_lines(&self) -> Option<Rc<lumen_core::textlines::TextLines>> {
        let viewer = self.preview.viewer.as_ref()?;
        if viewer.is_binary || viewer.truncated || !is_notebook_path(&viewer.path) {
            return None;
        }
        let identity = self.viewer_identity();
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some((cached, lines)) = cache.as_ref()
                && *cached == identity
            {
                return lines.clone();
            }
            let lines = notebook_to_markdown(&viewer.lines.join("\n")).map(|markdown| {
                Rc::new(lumen_core::textlines::TextLines::from_text(
                    markdown,
                    lumen_core::textlines::MAX_LINES,
                ))
            });
            *cache = Some((identity, lines.clone()));
            lines
        })
    }
}

/// The bytes of a picture output (`data` is its base64 text).
#[must_use]
pub fn notebook_image_bytes(data: &str) -> Option<Vec<u8>> {
    crate::attachments::decode_base64(data)
}
