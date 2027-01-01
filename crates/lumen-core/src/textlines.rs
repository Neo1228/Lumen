//! The lines of a file as one buffer with the offset of each line: about the file's size plus four
//! bytes a line, where a `String` per line costs twenty-four bytes and an allocation each.

use std::ops::{Index, Range};

/// Most lines the viewer and the editor hold for one file. Past it only the first lines are shown,
/// read-only: what is kept per line on the way to the screen would dwarf the text.
pub const MAX_LINES: usize = 4_000_000;

/// Lines of a text, as `str::lines` splits it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextLines {
    /// The lines joined by `\n`, without one after the last.
    text: String,
    /// Where each line starts in `text`. A file is far below 4 GiB.
    starts: Vec<u32>,
    /// Lines past [`MAX_LINES`] were left out.
    cut: bool,
}

/// Anything that hands out lines by number, so that the scanners read a buffer or a list alike.
pub trait LineSource {
    fn count(&self) -> usize;
    /// Line `index`, empty past the end.
    fn line(&self, index: usize) -> &str;

    /// The lines of `range`, cut at the end.
    fn span(
        &self,
        range: Range<usize>,
    ) -> impl DoubleEndedIterator<Item = &str> + ExactSizeIterator<Item = &str> {
        let end = range.end.min(self.count());
        (range.start.min(end)..end).map(|index| self.line(index))
    }

    fn all(&self) -> impl DoubleEndedIterator<Item = &str> + ExactSizeIterator<Item = &str> {
        self.span(0..self.count())
    }
}

impl<S: AsRef<str>, const N: usize> LineSource for [S; N] {
    fn count(&self) -> usize {
        N
    }

    fn line(&self, index: usize) -> &str {
        self.as_slice().line(index)
    }
}

impl<S: AsRef<str>> LineSource for [S] {
    fn count(&self) -> usize {
        self.len()
    }

    fn line(&self, index: usize) -> &str {
        self.get(index).map_or("", AsRef::as_ref)
    }
}

impl<S: AsRef<str>> LineSource for Vec<S> {
    fn count(&self) -> usize {
        self.len()
    }

    fn line(&self, index: usize) -> &str {
        self.as_slice().line(index)
    }
}

impl LineSource for std::sync::Arc<TextLines> {
    fn count(&self) -> usize {
        self.len()
    }

    fn line(&self, index: usize) -> &str {
        self.as_ref().line(index)
    }
}

impl LineSource for TextLines {
    fn count(&self) -> usize {
        self.len()
    }

    fn line(&self, index: usize) -> &str {
        self.get(index).unwrap_or("")
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a file is read up to 128 MiB, far below u32::MAX"
)]
fn offset(at: usize) -> u32 {
    at as u32
}

impl TextLines {
    /// The lines joined by `\n`, without one after the last.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Split `text` in place: no second copy unless it has `\r` line ends. At most `max` lines are
    /// kept.
    #[must_use]
    pub fn from_text(mut text: String, max: usize) -> Self {
        if text.contains('\r') {
            let mut joined = String::with_capacity(text.len());
            for line in text.split_inclusive('\n') {
                match line.strip_suffix('\n') {
                    Some(body) => {
                        joined.push_str(body.strip_suffix('\r').unwrap_or(body));
                        joined.push('\n');
                    }
                    None => joined.push_str(line),
                }
            }
            text = joined;
        }
        if text.is_empty() {
            return Self::default();
        }
        if text.ends_with('\n') {
            text.pop();
        }
        let count = text.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let mut starts = Vec::with_capacity(count.min(max));
        let breaks = text.match_indices('\n').map(|(at, _)| at + 1);
        starts.extend(std::iter::once(0).chain(breaks).take(max).map(offset));
        let cut = count > max;
        if cut && let Some(end) = text.match_indices('\n').nth(max.saturating_sub(1)) {
            let end = end.0;
            text.truncate(end);
        }
        text.shrink_to_fit();
        Self { text, starts, cut }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// Whether the file had more lines than are held.
    #[must_use]
    pub fn is_cut(&self) -> bool {
        self.cut
    }

    /// Bytes of memory the lines take.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.text.capacity() + self.starts.capacity() * size_of::<u32>()
    }

    fn start(&self, index: usize) -> usize {
        self.starts
            .get(index)
            .map_or(self.text.len(), |at| *at as usize)
    }

    #[must_use]
    pub fn get(&self, index: usize) -> Option<&str> {
        let from = *self.starts.get(index)? as usize;
        let to = self
            .starts
            .get(index + 1)
            .map_or(self.text.len(), |next| *next as usize - 1);
        self.text.get(from..to)
    }

    #[must_use]
    pub fn first(&self) -> Option<&str> {
        self.get(0)
    }

    #[must_use]
    pub fn last(&self) -> Option<&str> {
        self.get(self.len().checked_sub(1)?)
    }

    pub fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = &str> + ExactSizeIterator<Item = &str> + Clone {
        (0..self.len()).map(|index| self.get(index).unwrap_or(""))
    }

    /// All lines joined by `\n`.
    #[must_use]
    pub fn joined(&self) -> &str {
        &self.text
    }

    /// The lines joined by `separator`.
    #[must_use]
    pub fn join(&self, separator: &str) -> String {
        if separator == "\n" {
            self.text.clone()
        } else {
            self.text.replace('\n', separator)
        }
    }

    /// Replace the lines of `range` by `new`.
    pub fn splice<'a>(&mut self, range: Range<usize>, new: impl IntoIterator<Item = &'a str>) {
        let end = range.end.min(self.len());
        let head = range.start.min(end);
        let mut from = self.start(head);
        let to = self.start(end);
        let tail = end < self.len();
        let mut segment = String::new();
        let mut added = Vec::new();
        for line in new {
            // After the last line a break comes before each new one, elsewhere after it.
            if !tail && (!added.is_empty() || (head == self.len() && head > 0)) {
                segment.push('\n');
            }
            added.push(segment.len());
            segment.push_str(line);
            if tail {
                segment.push('\n');
            }
        }
        // Removing the last lines takes the break before them too.
        if !tail && added.is_empty() && head > 0 && head < self.len() {
            from -= 1;
        }
        let base = from;
        let grow = segment.len() as isize - (to - from) as isize;
        self.text.replace_range(from..to, &segment);
        for start in &mut self.starts[end..] {
            *start = offset((*start as isize + grow).max(0) as usize);
        }
        self.starts
            .splice(head..end, added.into_iter().map(|at| offset(base + at)));
    }
}

impl Index<usize> for TextLines {
    type Output = str;

    fn index(&self, index: usize) -> &str {
        self.line(index)
    }
}

impl<S: AsRef<str>> FromIterator<S> for TextLines {
    fn from_iter<I: IntoIterator<Item = S>>(lines: I) -> Self {
        let mut out = Self::default();
        for line in lines {
            if !out.starts.is_empty() {
                out.text.push('\n');
            }
            out.starts.push(offset(out.text.len()));
            out.text.push_str(line.as_ref());
        }
        out
    }
}

impl<S: AsRef<str>> From<Vec<S>> for TextLines {
    fn from(lines: Vec<S>) -> Self {
        lines.into_iter().collect()
    }
}

impl<S: AsRef<str>> PartialEq<Vec<S>> for TextLines {
    fn eq(&self, other: &Vec<S>) -> bool {
        self.iter().eq(other.iter().map(AsRef::as_ref))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(lines: &TextLines) -> Vec<&str> {
        lines.iter().collect()
    }

    #[test]
    fn splits_as_str_lines_does_and_cuts_past_the_limit() {
        for text in [
            "",
            "a",
            "a\n",
            "\n",
            "\n\n",
            "a\r\nb\r\n",
            "a\r",
            "a\r\r\nb",
            "x\n\ny",
        ] {
            let got = TextLines::from_text(text.to_owned(), 100);
            assert_eq!(held(&got), text.lines().collect::<Vec<_>>(), "{text:?}");
            assert!(!got.is_cut());
        }
        let cut = TextLines::from_text("a\nb\nc\n".to_owned(), 2);
        assert_eq!(held(&cut), ["a", "b"]);
        assert!(cut.is_cut());
        let newlines = TextLines::from_text("\n".repeat(10_000), 100);
        assert_eq!(newlines.len(), 100);
        assert!(newlines.held_bytes() < 1_000, "{}", newlines.held_bytes());
    }

    #[test]
    fn splicing_matches_the_same_splice_of_a_list() {
        let lists: [&[&str]; 5] = [&[], &[""], &["a"], &["a", "", "bc"], &["", "", ""]];
        for old in lists {
            for new in lists {
                for head in 0..=old.len() {
                    for end in head..=old.len() {
                        let mut lines: TextLines = old.iter().collect();
                        let mut want = old.to_vec();
                        lines.splice(head..end, new.iter().copied());
                        want.splice(head..end, new.iter().copied());
                        assert_eq!(held(&lines), want, "{old:?} {head}..{end} {new:?}");
                        assert_eq!(lines, want.iter().collect::<TextLines>());
                    }
                }
            }
        }
    }
}
