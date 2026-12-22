//! Jupyter notebooks in the file viewer: the open `.ipynb` is rendered through the Markdown
//! preview from a Markdown conversion that is rebuilt only when the file's text changes.

use std::cell::RefCell;
use std::rc::Rc;

use lumen_editor::notebook::notebook_to_markdown;

use crate::State;

/// Markdown lines of a notebook, or `None` when it cannot be converted.
type Converted = Option<Rc<Vec<String>>>;

thread_local! {
    static CACHE: RefCell<Option<(u64, Converted)>> = const { RefCell::new(None) };
}

/// Whether `path` names a Jupyter notebook.
pub(crate) fn is_notebook_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".ipynb")
}

impl State {
    /// Markdown lines of the open notebook, or `None` for any other file or a notebook that
    /// cannot be converted (not nbformat 4, or cut short by the size limit).
    #[must_use]
    pub fn viewer_notebook_lines(&self) -> Option<Rc<Vec<String>>> {
        let viewer = self.viewer.as_ref()?;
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
            let lines = notebook_to_markdown(&viewer.lines.join("\n"))
                .map(|markdown| Rc::new(markdown.lines().map(str::to_owned).collect()));
            *cache = Some((identity, lines.clone()));
            lines
        })
    }
}
