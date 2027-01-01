//! What is turned off for the open file because of its size or shape, and the line saying so.

use lumen_core::textfield::code::is_long_line;
use lumen_core::textlines::MAX_LINES;
use lumen_editor::limits::{EDIT_MAX_BYTES, LARGE_FILE_BYTES};

use super::recovery::MAX_COPY_BYTES;
use crate::State;

/// `(path, viewer revision, has a very long line)`, so the lines are read once per revision.
pub(crate) type LongLineCache = std::cell::RefCell<Option<(String, u64, bool)>>;

/// Whether a large file loses a view it would otherwise have: a rendered page or a table. The
/// picture of an SVG is drawn outside the app, up to the size its reader takes.
fn loses_a_preview(path: &str, size: u64) -> bool {
    let extension = std::path::Path::new(path)
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    match extension.as_deref() {
        Some("md" | "markdown" | "ipynb" | "csv" | "tsv" | "json") => true,
        Some("svg") => size > lumen_documents::MAX_SVG_BYTES as u64,
        _ => false,
    }
}

impl State {
    /// The open file is too large for the parts that read all of it after an edit: language
    /// server, folding, outline and rendered previews.
    #[must_use]
    pub fn large_file(&self) -> bool {
        self.preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| !viewer.is_binary && viewer.size > LARGE_FILE_BYTES as u64)
    }

    fn has_long_line(&self) -> bool {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return false;
        };
        let mut cache = self.code.tools.long_line.borrow_mut();
        if let Some((path, rev, long)) = cache.as_ref()
            && *path == viewer.path
            && *rev == viewer.rev
        {
            return *long;
        }
        let long = viewer.lines.iter().any(is_long_line);
        *cache = Some((viewer.path.clone(), viewer.rev, long));
        long
    }

    /// 0-based line and character column of `offset`, through the line index, so the text before
    /// the caret is not read again on every frame.
    pub(super) fn indexed_line_col(&self, text: &str, offset: usize) -> (usize, usize) {
        self.sync_line_index(text);
        let metrics = self.code.tools.metrics.borrow();
        let offset = text.floor_char_boundary(offset.min(text.len()));
        // The empty line after a final break is not in the index.
        if offset == text.len() && text.ends_with('\n') {
            return (metrics.line_count(), 0);
        }
        let line = metrics.line_of(offset);
        let column = text[metrics.line_start(line).min(offset)..offset]
            .chars()
            .count();
        (line, column)
    }

    /// One line saying what is off for the open file and why; `None` for an ordinary file.
    #[must_use]
    pub fn editor_limit_notice(&self) -> Option<String> {
        let viewer = self.preview.viewer.as_ref()?;
        if viewer.is_binary || viewer.image_png.is_some() {
            return None;
        }
        let lang = self.lang();
        let previews = loses_a_preview(&viewer.path, viewer.size);
        let mib = |bytes: usize| lumen_i18n::Arg::Usize(bytes / (1024 * 1024));
        let size = if viewer.lines.is_cut() {
            Some(lumen_i18n::text_args(
                lang,
                "editor_files.limits.lines",
                &[("limit", lumen_i18n::Arg::Usize(MAX_LINES))],
            ))
        } else if viewer.size > EDIT_MAX_BYTES as u64 {
            Some(lumen_i18n::text_args(
                lang,
                "editor_files.limits.read_only",
                &[("limit", mib(EDIT_MAX_BYTES))],
            ))
        } else if viewer.size > MAX_COPY_BYTES as u64 {
            Some(lumen_i18n::text_args(
                lang,
                if previews {
                    "editor_files.limits.huge"
                } else {
                    "editor_files.limits.huge_code"
                },
                &[("limit", mib(MAX_COPY_BYTES))],
            ))
        } else if self.large_file() {
            Some(lumen_i18n::text_args(
                lang,
                if previews {
                    "editor_files.limits.large"
                } else {
                    "editor_files.limits.large_code"
                },
                &[("limit", mib(LARGE_FILE_BYTES))],
            ))
        } else {
            None
        };
        let long = self
            .has_long_line()
            .then(|| lumen_i18n::text(lang, "editor_files.limits.long_line"));
        match (size, long) {
            (Some(size), Some(long)) => Some(format!("{size} {long}")),
            (size, long) => size.or(long),
        }
    }
}
