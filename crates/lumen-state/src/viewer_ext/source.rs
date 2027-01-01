//! The text of document files, which the app holds beside their pictures. An SVG file has a
//! source view, so its text counts in what the app holds of documents; a PDF has none, and only
//! its head is read.

use std::collections::{HashMap, HashSet};

use lumen_editor::metrics::EditorMetrics;

use super::Request;
use crate::State;
use crate::editor::StashedBuffer;

/// Bytes of a PDF that the file reader takes: it is shown by its viewer, never as text.
pub(crate) const PDF_HEAD_BYTES: u64 = 1024;
/// Largest SVG file whose text is read whole.
pub(crate) const MAX_SVG_TEXT_FILE: u64 = lumen_documents::MAX_SVG_BYTES as u64;
/// Memory for the text of the SVG file on screen; what is beyond it is left out.
pub(crate) const MAX_SVG_TEXT_BYTES: usize = 128 * 1024 * 1024;
/// Memory for the text of all other open and recently closed SVG files together.
pub(crate) const MAX_RESTING_TEXT_BYTES: usize = 32 * 1024 * 1024;

fn has_extension(path: &str, wanted: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(wanted))
}

pub(crate) fn is_pdf(path: &str) -> bool {
    has_extension(path, "pdf")
}

pub(crate) fn is_svg(path: &str) -> bool {
    has_extension(path, "svg")
}

/// What one line takes: its text, in pieces of 16 bytes, and its place in the list.
fn line_bytes(line: &str) -> usize {
    line.len().next_multiple_of(16) + size_of::<String>()
}

fn text_bytes(lines: &[String]) -> usize {
    lines.iter().map(|line| line_bytes(line)).sum()
}

/// The lines of an SVG file that fit in `most` bytes, and whether some did not.
pub(crate) fn lines_within(text: &str, most: usize) -> (Vec<String>, bool) {
    let mut left = most;
    let fits = text
        .lines()
        .take_while(|line| {
            let rest = left.checked_sub(line_bytes(line));
            left = rest.unwrap_or(left);
            rest.is_some()
        })
        .count();
    // Of the right size from the start: a list that grows takes twice as much for a moment.
    let mut lines = Vec::with_capacity(fits);
    lines.extend(text.lines().take(fits).map(str::to_owned));
    (lines, text.lines().nth(fits).is_some())
}

impl State {
    /// Forget the text of SVG files that are not in the viewer, the largest first, until the
    /// rest is small enough. The file is read again when it comes back.
    pub(crate) fn trim_resting_sources(&mut self) {
        let live = self.preview.viewer.as_ref().map(|v| v.path.clone());
        let tabs = &mut self.code.tools.tabs;
        let mut held: HashMap<String, usize> = HashMap::new();
        // The split pane and a tab can point at the same lines.
        let mut counted = HashSet::new();
        let stashed = tabs.slots.iter().filter_map(|slot| slot.payload.as_ref());
        let closed = tabs.closed.iter().map(|closed| &closed.payload);
        let split = tabs.split.iter().map(|split| &split.viewer);
        for viewer in stashed.chain(closed).map(|held| &held.viewer).chain(split) {
            if is_svg(&viewer.path)
                && live.as_ref() != Some(&viewer.path)
                && counted.insert(std::sync::Arc::as_ptr(&viewer.lines))
            {
                *held.entry(viewer.path.clone()).or_default() += text_bytes(&viewer.lines);
            }
        }
        let mut total: usize = held.values().sum();
        let mut largest: Vec<(usize, String)> = held.into_iter().map(|(p, n)| (n, p)).collect();
        largest.sort();
        while total > MAX_RESTING_TEXT_BYTES
            && let Some((bytes, path)) = largest.pop()
        {
            total -= bytes;
            let slots = tabs.slots.iter_mut().filter_map(|s| s.payload.as_mut());
            let closed = tabs.closed.iter_mut().map(|closed| &mut closed.payload);
            for held in slots.chain(closed).filter(|held| held.viewer.path == path) {
                forget_text(held);
            }
            if let Some(split) = tabs.split.as_mut().filter(|s| s.viewer.path == path) {
                split.viewer.lines = std::sync::Arc::default();
            }
        }
    }

    /// Whether the text of the SVG file on screen was forgotten while it was away.
    pub(super) fn source_is_missing(&self) -> bool {
        self.preview.viewer.as_ref().is_some_and(|viewer| {
            is_svg(&viewer.path)
                && !viewer.is_binary
                && viewer.size > 0
                && viewer.lines.is_empty()
                && !self.code.edit_mode
        })
    }

    pub(super) fn want_missing_source(&self) {
        if self.source_is_missing()
            && let Some(viewer) = self.preview.viewer.as_ref()
        {
            self.code.tools.ext.want(Request::SvgText {
                path: viewer.path.clone(),
            });
        }
    }

    /// The text that was missing. A file that is gone or empty now has one empty line, so that
    /// it is not asked for again.
    pub(super) fn fill_missing_source(&mut self, path: &str, mut read: crate::files::OpenResult) {
        let shown = self.preview.viewer.as_ref().is_some_and(|v| v.path == path);
        if !shown || !self.source_is_missing() {
            return;
        }
        if read.lines.is_empty() {
            read.lines.push(String::new());
        }
        if let Some(error) = read.error.take() {
            self.status = crate::status::StatusMessage::from(error);
        }
        self.replace_viewer_content(read);
    }
}

fn forget_text(held: &mut StashedBuffer) {
    held.viewer.lines = std::sync::Arc::default();
    held.viewer.rev = held.viewer.rev.wrapping_add(1);
    held.viewer.search_matches.clear();
    held.metrics = EditorMetrics::default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::read_file_job;

    /// 3 MB that as lines would be 75.
    #[test]
    fn a_pdf_is_never_read_as_text() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-source", "pdf");
        let root = lumen_common::paths::canonicalize(&*dir).expect("folder");
        let size = 3_000_000;
        let text = format!("%PDF-1.7{}", "\n".repeat(size));
        for name in ["a.pdf", "A.PDF", "a.txt"] {
            let path = root.join(name);
            std::fs::write(&path, &text).expect("written");
            let read = read_file_job(root.clone(), path, name.to_owned(), 1);
            assert_eq!(read.error, None);
            assert_eq!(read.size, text.len() as u64);
            if name == "a.txt" {
                assert_eq!((read.is_binary, read.lines.len()), (false, size));
            } else {
                assert!(read.is_binary && read.truncated);
                assert!(read.lines.len() <= 64, "{} lines", read.lines.len());
            }
        }
    }

    #[test]
    fn the_text_of_an_svg_ends_at_its_limit() {
        // Each empty line takes 24 bytes, one with text 16 more.
        let (lines, cut) = lines_within("\n\nabc\n\n", 24 * 3 + 16);
        assert_eq!(
            (lines.as_slice(), cut),
            (["", "", "abc"].map(String::from).as_slice(), true)
        );
        let (lines, cut) = lines_within("a\nb", 80);
        assert_eq!((lines.len(), cut, text_bytes(&lines)), (2, false, 80));
    }

    /// What `docs/architecture/security.md` says adds up.
    #[test]
    fn the_limits_add_up_to_what_is_promised() {
        let pdf = lumen_documents::MAX_PDF_BYTES;
        assert!(MAX_SVG_TEXT_BYTES + lumen_documents::MAX_SVG_BYTES <= pdf);
        let answer = 64 * 1024 * 1024;
        let held = super::super::MAX_PICTURE_BYTES + MAX_RESTING_TEXT_BYTES + pdf + answer;
        assert!(held <= 512 * 1024 * 1024, "{held}");
    }
}
