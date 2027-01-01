//! Line and wrapped-row indexes for the open editor and the read-only viewer.
//!
//! The viewer paints only the rows on screen, so it needs two lookups: which logical line owns a
//! wrapped row, and how many wrapped rows precede a line. Both are answered from a cached index
//! instead of walking the file every frame. Editing updates the index from the line splice the
//! viewer already computes, so a keystroke never re-scans the buffer.

use std::sync::Arc;

use lumen_core::textlines::{LineSource, MAX_LINES, TextLines};

use lumen_core::textfield::code;

use crate::code_scan::{Carry, Syntax};
use crate::lsp::{LineSpan, line_spans};

/// Logical lines `[head, old_end)` of the old text were replaced by `[head, new_end)` of the new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSplice {
    pub head: usize,
    pub old_end: usize,
    pub new_end: usize,
}

/// Byte offset of every logical line start, plus the text length for the line after the end.
#[derive(Clone, Debug, Default)]
pub struct LineIndex {
    starts: Vec<usize>,
    text_len: usize,
    /// The buffer's last byte is a line break (an empty buffer has none).
    trailing_newline: bool,
}

impl LineIndex {
    pub fn rebuild(&mut self, text: &str) {
        self.starts.clear();
        self.starts.push(0);
        for (at, byte) in text.bytes().enumerate() {
            if byte == b'\n' && at + 1 < text.len() {
                self.starts.push(at + 1);
            }
        }
        self.text_len = text.len();
        self.trailing_newline = text.ends_with('\n');
    }

    pub fn line_count(&self) -> usize {
        self.starts.len().max(1)
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.starts
            .get(line)
            .copied()
            .unwrap_or(self.text_len)
            .min(self.text_len)
    }

    pub fn line_of(&self, offset: usize) -> usize {
        let offset = offset.min(self.text_len);
        self.starts
            .partition_point(|start| *start <= offset)
            .saturating_sub(1)
    }

    /// Apply a line splice. Only the changed region is scanned; the unchanged tail keeps its
    /// starts shifted by the byte delta.
    pub fn apply(&mut self, text: &str, splice: LineSplice) {
        if self.starts.is_empty() {
            self.starts.push(0);
        }
        let old_len = self.text_len;
        let old_line_count = self.line_count();
        // When the splice appends after the old last line, the old buffer had no trailing line
        // break: the new line starts one byte past the old end, after the inserted break.
        let appended = splice.head == old_line_count && !self.trailing_newline;
        let start_byte = if appended {
            old_len + 1
        } else {
            self.line_start(splice.head)
        };
        let old_end_byte = self.starts.get(splice.old_end).copied().unwrap_or(old_len);
        let mut new_starts = Vec::with_capacity(splice.new_end.saturating_sub(splice.head));
        let mut at = start_byte;
        for _ in splice.head..splice.new_end {
            new_starts.push(at);
            match text[at..].find('\n') {
                Some(found) => at += found + 1,
                None => {
                    at = text.len();
                    break;
                }
            }
        }
        let new_count = self.line_count_after(splice);
        let new_end_byte = if splice.new_end < new_count {
            at
        } else {
            text.len()
        };
        let delta = new_end_byte as isize - old_end_byte as isize;
        if splice.old_end < self.starts.len() {
            self.starts.splice(splice.head..splice.old_end, new_starts);
            if delta != 0 {
                for start in &mut self.starts[splice.new_end..] {
                    *start = (*start as isize + delta).max(0) as usize;
                }
            }
        } else {
            self.starts.splice(splice.head.., new_starts);
        }
        self.text_len = text.len();
        self.trailing_newline = text.ends_with('\n');
    }

    #[cfg(test)]
    pub fn starts_snapshot(&self) -> &[usize] {
        &self.starts
    }

    fn line_count_after(&self, splice: LineSplice) -> usize {
        let old = self.line_count();
        old - (splice.old_end - splice.head) + (splice.new_end - splice.head)
    }
}

/// Per-line wrapped-row counts with a Fenwick tree for prefix sums. A typing edit changes one
/// line's count (O(log n)); a line split/join rebuilds the tree (O(n) but rare).
#[derive(Clone, Debug, Default)]
pub struct WrapIndex {
    max_chars: usize,
    counts: Vec<u32>,
    tree: Vec<u32>,
    total: u32,
}

impl WrapIndex {
    pub fn rebuild<'a>(&mut self, lines: impl Iterator<Item = &'a str>, max_chars: usize) {
        self.max_chars = max_chars;
        let mut scratch = Vec::new();
        self.counts = lines
            .map(|line| {
                code::wrap_code_line_count_with(line, max_chars, &mut scratch).max(1) as u32
            })
            .collect();
        if self.counts.is_empty() {
            self.counts.push(1);
        }
        self.rebuild_tree();
    }

    fn rebuild_tree(&mut self) {
        self.tree = vec![0; self.counts.len() + 1];
        for (index, count) in self.counts.iter().enumerate() {
            let mut at = index + 1;
            while at < self.tree.len() {
                self.tree[at] += *count;
                at += at.isolate_lowest_one();
            }
        }
        self.total = self.counts.iter().sum();
    }

    pub fn apply<L: LineSource + ?Sized>(
        &mut self,
        lines: &L,
        splice: LineSplice,
        max_chars: usize,
    ) {
        if self.max_chars != max_chars || self.counts.is_empty() {
            self.rebuild(lines.all(), max_chars);
            return;
        }
        let old_lines = splice.old_end - splice.head;
        let new_lines = splice.new_end - splice.head;
        let mut scratch = Vec::new();
        let replacement: Vec<u32> = lines
            .span(splice.head..splice.new_end)
            .map(|line| {
                code::wrap_code_line_count_with(line, max_chars, &mut scratch).max(1) as u32
            })
            .collect();
        if old_lines == new_lines {
            for (offset, count) in replacement.into_iter().enumerate() {
                let index = splice.head + offset;
                if self.counts[index] != count {
                    let delta = i64::from(count) - i64::from(self.counts[index]);
                    self.counts[index] = count;
                    self.total = (i64::from(self.total) + delta).max(0) as u32;
                    self.add(index, delta);
                }
            }
        } else {
            self.counts.splice(splice.head..splice.old_end, replacement);
            self.rebuild_tree();
        }
    }

    fn add(&mut self, index: usize, delta: i64) {
        let mut at = index + 1;
        while at < self.tree.len() {
            self.tree[at] = (i64::from(self.tree[at]) + delta).max(0) as u32;
            at += at.isolate_lowest_one();
        }
    }

    /// Wrapped rows in the whole text.
    pub fn total_rows(&self) -> usize {
        self.total as usize
    }

    /// Wrapped rows before `line`.
    pub fn row_of_line(&self, line: usize) -> usize {
        let mut at = line.min(self.counts.len());
        let mut sum = 0u32;
        while at > 0 {
            sum += self.tree.get(at).copied().unwrap_or(0);
            at -= at.isolate_lowest_one();
        }
        sum as usize
    }

    /// The logical line that owns wrapped `row` (clamped to the last line).
    pub fn line_at_row(&self, row: usize) -> usize {
        if self.counts.is_empty() {
            return 0;
        }
        let row = row.min(self.total.saturating_sub(1) as usize) as u32;
        let mut low = 0usize;
        let mut high = self.counts.len();
        while low < high {
            let mid = (low + high) / 2;
            if self.row_of_line(mid + 1) as u32 <= row {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        low.min(self.counts.len() - 1)
    }
}

/// Characters of `line` as drawn: a very long line shows as rows of bounded width.
fn shown_width(line: &str) -> u32 {
    if code::is_long_line(line) {
        code::LONG_ROW_CHARS as u32
    } else {
        line.chars().count() as u32
    }
}

/// Lines between two remembered comment and string states.
const CARRY_STRIDE: usize = 256;

/// Whole-text facts the view asks for on every frame, kept per revision.
#[derive(Clone, Debug, Default)]
struct ViewCache {
    /// Characters of each line, and the most of them.
    widths: Vec<u32>,
    widest: u32,
    /// Syntax state before line `n * CARRY_STRIDE`, as far as it was needed.
    carries: Vec<Carry>,
    spans: Option<(u64, Arc<[LineSpan]>)>,
    lines_read: usize,
}

impl ViewCache {
    fn clear(&mut self) {
        self.widths.clear();
        self.widest = 0;
        self.carries.clear();
        self.spans = None;
    }

    fn splice<L: LineSource + ?Sized>(&mut self, lines: &L, splice: LineSplice) {
        self.spans = None;
        self.carries.truncate(splice.head / CARRY_STRIDE + 1);
        if self.widths.len() + splice.new_end != lines.count() + splice.old_end {
            self.widths.clear();
            return;
        }
        let added: Vec<u32> = lines
            .span(splice.head..splice.new_end)
            .map(shown_width)
            .collect();
        self.lines_read += added.len();
        let longest = added.iter().copied().max().unwrap_or(0);
        let lost = self
            .widths
            .splice(splice.head..splice.old_end, added)
            .max()
            .unwrap_or(0);
        self.widest = if lost >= self.widest && longest < lost {
            self.widths.iter().copied().max().unwrap_or(0)
        } else {
            self.widest.max(longest)
        };
    }
}

/// Whether the index describes the editable buffer yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Source {
    #[default]
    None,
    Editor,
}

/// What the wrap index was built from, so a stale index is never read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WrapOrigin {
    /// The read-only viewer's lines, identified by a content fingerprint.
    Viewer(u64),
    /// The editable buffer at this text revision.
    Editor(u64),
}

/// Line starts plus wrapped rows for one text at one width.
#[derive(Clone, Debug, Default)]
pub struct EditorMetrics {
    source: Source,
    rev: u64,
    max_chars: usize,
    lines: LineIndex,
    wrap: WrapIndex,
    wrap_origin: Option<WrapOrigin>,
    view: ViewCache,
}

impl EditorMetrics {
    pub fn editor_rev(&self) -> Option<u64> {
        (self.source == Source::Editor).then_some(self.rev)
    }

    /// The same text was stashed and restored under a fresh global revision: keep the line
    /// and wrap index without a rebuild.
    pub fn rebase_editor_rev(&mut self, rev: u64) {
        if self.source == Source::Editor {
            self.rev = rev;
        }
        if let Some(WrapOrigin::Editor(_)) = self.wrap_origin {
            self.wrap_origin = Some(WrapOrigin::Editor(rev));
        }
    }

    pub fn max_chars(&self) -> usize {
        self.max_chars
    }

    pub fn rebuild_from_text(&mut self, rev: u64, text: &str, max_chars: usize) {
        self.view.clear();
        self.source = Source::Editor;
        self.rev = rev;
        self.max_chars = max_chars;
        self.lines.rebuild(text);
        // Before the view reports a width there is nothing to wrap to.
        if max_chars == 0 {
            self.wrap_origin = None;
        } else {
            self.wrap.rebuild(logical_lines(text), max_chars);
            self.wrap_origin = Some(WrapOrigin::Editor(rev));
        }
    }

    /// Follow one edit. The line starts and the wrap index each advance only from the exact
    /// revision before this one; anything else is dropped and rebuilt on next use.
    pub fn apply_editor<L: LineSource + ?Sized>(
        &mut self,
        rev: u64,
        text: &str,
        lines: &L,
        splice: LineSplice,
    ) {
        let before = rev.wrapping_sub(1);
        if self.source == Source::Editor {
            if self.rev == before {
                self.lines.apply(text, splice);
                self.rev = rev;
            } else {
                self.source = Source::None;
            }
        }
        if self.wrap_origin == Some(WrapOrigin::Editor(before)) {
            self.view.splice(lines, splice);
            self.wrap.apply(lines, splice, self.max_chars);
            self.wrap_origin = Some(WrapOrigin::Editor(rev));
        } else {
            self.view.clear();
            self.wrap_origin = None;
        }
    }

    /// Make the wrap index describe `lines` at `max_chars`. `fingerprint` identifies the viewer's
    /// content; while editing, `editor_rev` is the buffer revision the lines mirror, which the
    /// per-keystroke updates keep current without a rescan. Returns whether it had to rebuild.
    pub fn sync_viewer<L: LineSource + ?Sized>(
        &mut self,
        fingerprint: u64,
        editor_rev: Option<u64>,
        lines: &L,
        max_chars: usize,
    ) -> bool {
        let fresh = self.max_chars == max_chars
            && match self.wrap_origin {
                Some(WrapOrigin::Viewer(known)) => editor_rev.is_none() && known == fingerprint,
                Some(WrapOrigin::Editor(known)) => editor_rev == Some(known),
                None => false,
            };
        if fresh {
            return false;
        }
        self.view.clear();
        self.max_chars = max_chars;
        self.wrap.rebuild(lines.all(), max_chars);
        self.wrap_origin = Some(match editor_rev {
            Some(rev) => WrapOrigin::Editor(rev),
            None => WrapOrigin::Viewer(fingerprint),
        });
        true
    }

    /// Characters of the longest of `lines`, counted once per revision.
    pub fn widest_line<L: LineSource + ?Sized>(&mut self, lines: &L) -> usize {
        let view = &mut self.view;
        if view.widths.len() != lines.count() {
            view.widths = lines.all().map(shown_width).collect();
            view.widest = view.widths.iter().copied().max().unwrap_or(0);
            view.lines_read += lines.count();
        }
        view.widest as usize
    }

    /// The syntax state before line `line`: resumed from the nearest remembered
    /// one, so a frame reads less than a stride of lines off screen.
    pub fn carry_before<L: LineSource + ?Sized>(
        &mut self,
        syntax: Syntax,
        lines: &L,
        line: usize,
    ) -> Carry {
        let view = &mut self.view;
        let line = line.min(lines.count());
        let block = line / CARRY_STRIDE;
        if view.carries.is_empty() {
            view.carries.push(Carry::default());
        }
        while view.carries.len() <= block {
            let from = (view.carries.len() - 1) * CARRY_STRIDE;
            let mut carry = view.carries[view.carries.len() - 1];
            for text in lines.span(from..from + CARRY_STRIDE) {
                carry = syntax.advance(carry, text);
            }
            view.lines_read += CARRY_STRIDE;
            view.carries.push(carry);
        }
        view.lines_read += line - block * CARRY_STRIDE;
        lines
            .span(block * CARRY_STRIDE..line)
            .fold(view.carries[block], |carry, text| {
                syntax.advance(carry, text)
            })
    }

    /// The server's view of where the lines of `text`, at revision `rev`, lie.
    pub fn line_spans(&mut self, rev: u64, text: &str) -> Arc<[LineSpan]> {
        match &self.view.spans {
            Some((known, spans)) if *known == rev => Arc::clone(spans),
            _ => {
                let spans = Arc::<[LineSpan]>::from(line_spans(text));
                self.view.spans = Some((rev, Arc::clone(&spans)));
                spans
            }
        }
    }

    /// Wrapped rows in the synced lines.
    pub fn total_rows(&self) -> usize {
        self.wrap.total_rows()
    }

    /// The logical line that owns wrapped `row`.
    pub fn line_at_row(&self, row: usize) -> usize {
        self.wrap.line_at_row(row)
    }

    /// Wrapped rows before `line`.
    pub fn row_of_line(&self, line: usize) -> usize {
        self.wrap.row_of_line(line)
    }

    /// Byte offset where `line` starts.
    pub fn line_start(&self, line: usize) -> usize {
        self.lines.line_start(line)
    }

    /// Logical lines of the indexed text, at least one.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.lines.line_count()
    }

    /// Logical line holding byte `offset`.
    pub fn line_of(&self, offset: usize) -> usize {
        self.lines.line_of(offset)
    }
}

/// `str::lines` semantics with the one empty line an empty buffer still has.
pub fn logical_lines(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    let empty = text.is_empty();
    text.split_terminator('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .chain(empty.then_some(""))
}

/// Update `rows` to `text` and report the logical-line splice. The unchanged head and tail are
/// matched against the text in place, without splitting it: a keystroke in a large file costs a
/// comparison of its bytes and allocates only the changed lines.
pub fn sync_plain_lines(rows: &mut TextLines, text: &str) -> Option<LineSplice> {
    let old_count = rows.len();
    // Where the next head line starts. A buffer without text still has one empty line.
    let mut start = 0usize;
    let mut head = 0usize;
    if !text.is_empty() {
        while let Some(row) = rows.get(head)
            && let Some(end) = line_end(text, start, row)
        {
            start = end;
            head += 1;
        }
    } else if rows.first().is_some_and(str::is_empty) {
        head = 1;
    }
    let mut tail = 0usize;
    let mut tail_start = text.len();
    let mut end = text.strip_suffix('\n').unwrap_or(text).len();
    while !text.is_empty() && tail < old_count - head && tail_start > start {
        let line = &text[..end];
        let body = line.strip_suffix('\r').unwrap_or(line);
        let row = &rows[old_count - 1 - tail];
        // A line loses one final `\r`, so a row ending in one needs a second in the text.
        if body.len() == line.len() && row.ends_with('\r') {
            break;
        }
        let Some(before) = body.strip_suffix(row) else {
            break;
        };
        if before.len() < start || !(before.is_empty() || before.ends_with('\n')) {
            break;
        }
        tail += 1;
        tail_start = before.len();
        end = before.len().saturating_sub(1);
    }
    let replacement: Vec<&str> = if text.is_empty() {
        (head == 0).then_some("").into_iter().collect()
    } else {
        text[start..tail_start]
            .split_terminator('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect()
    };
    let old_end = old_count - tail;
    let new_end = head + replacement.len();
    if head == old_end && head == new_end {
        return None;
    }
    rows.splice(head..old_end, replacement);
    Some(LineSplice {
        head,
        old_end,
        new_end,
    })
}

/// Where the line after `row` starts, when the line at `start` of `text` is exactly `row`.
fn line_end(text: &str, start: usize, row: &str) -> Option<usize> {
    let rest = text.get(start..).filter(|rest| !rest.is_empty())?;
    let after = rest.strip_prefix(row)?;
    let skip = match after.as_bytes() {
        [] if !row.ends_with('\r') => 0,
        [b'\n', ..] if !row.ends_with('\r') => 1,
        [b'\r'] => 1,
        [b'\r', b'\n', ..] => 2,
        _ => return None,
    };
    Some(text.len() - after.len() + skip)
}

/// Viewer rows of a buffer: its lines without line breaks, at least one.
pub fn editor_plain_lines(text: &str) -> TextLines {
    if text.is_empty() {
        return [""].into_iter().collect();
    }
    TextLines::from_text(text.to_owned(), MAX_LINES)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(lines: &[String]) -> String {
        let mut text = lines.join("\n");
        text.push('\n');
        text
    }

    #[test]
    fn line_index_tracks_splices_like_a_full_rebuild() {
        let mut text = String::new();
        let mut index = LineIndex::default();
        index.rebuild(&text);
        let mut seed = 7u64;
        let mut next = move |bound: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % bound.max(1) as u64) as usize
        };
        for step in 0..500 {
            let mut lines: Vec<String> = logical_lines(&text).map(str::to_owned).collect();
            let at = next(lines.len() + 1);
            match next(4) {
                0 => lines.insert(at, format!("new {step}")),
                1 if at < lines.len() => {
                    lines.remove(at);
                }
                2 if at < lines.len() => lines[at].push_str(" edited"),
                _ if at < lines.len() => lines[at].push('x'),
                _ => lines.push("tail".into()),
            }
            let new_text = text_of(&lines);
            let mut rows: TextLines = logical_lines(&text).map(str::to_owned).collect();
            let splice = sync_plain_lines(&mut rows, &new_text).expect("changed");
            index.apply(&new_text, splice);
            let mut want = LineIndex::default();
            want.rebuild(&new_text);
            assert_eq!(
                index.starts_snapshot(),
                want.starts_snapshot(),
                "step {step}"
            );
            assert_eq!(index.text_len, want.text_len, "step {step}");
            text = new_text;
        }
    }

    #[test]
    fn appending_after_a_missing_trailing_newline_keeps_the_new_line_start() {
        let old_text = "alpha\nbeta";
        let mut index = LineIndex::default();
        index.rebuild(old_text);
        let mut rows: TextLines = logical_lines(old_text).map(str::to_owned).collect();
        let new_text = "alpha\nbeta\ngamma";
        let splice = sync_plain_lines(&mut rows, new_text).expect("changed");
        index.apply(new_text, splice);
        let mut want = LineIndex::default();
        want.rebuild(new_text);
        assert_eq!(index.starts_snapshot(), want.starts_snapshot());
        assert_eq!(index.line_start(2), "alpha\nbeta\n".len());

        // Empty buffer: the first new line starts at 0, the second after the newline.
        let mut index = LineIndex::default();
        index.rebuild("");
        let mut rows: TextLines = logical_lines("").map(str::to_owned).collect();
        let new_text = "\nnext";
        let splice = sync_plain_lines(&mut rows, new_text).expect("changed");
        index.apply(new_text, splice);
        let mut want = LineIndex::default();
        want.rebuild(new_text);
        assert_eq!(index.starts_snapshot(), want.starts_snapshot());
    }

    #[test]
    fn wrap_rows_map_both_ways_and_survive_edits() {
        let lines: Vec<String> = (0..50)
            .map(|n| format!("line {n} {}", "x".repeat(n % 13)))
            .collect();
        let mut wrap = WrapIndex::default();
        wrap.rebuild(lines.iter().map(String::as_str), 20);
        assert!(wrap.total_rows() >= lines.len());
        for line in 0..lines.len() {
            let row = wrap.row_of_line(line);
            assert_eq!(wrap.line_at_row(row), line);
        }
        let mut edited = lines.clone();
        edited[10] = "a much longer line that wraps over several rows".into();
        let splice = LineSplice {
            head: 10,
            old_end: 11,
            new_end: 11,
        };
        wrap.apply(&edited, splice, 20);
        let mut want = WrapIndex::default();
        want.rebuild(edited.iter().map(String::as_str), 20);
        assert_eq!(wrap.counts, want.counts);
        assert_eq!(wrap.total_rows(), want.total_rows());
        for line in 0..edited.len() {
            assert_eq!(wrap.row_of_line(line), want.row_of_line(line));
        }
    }

    #[test]
    fn syncing_rows_in_place_ends_at_the_lines_of_the_new_text() {
        let texts = [
            "",
            "\n",
            "\n\n",
            "a",
            "a\n",
            "a\r\n",
            "a\r",
            "a\r\n",
            "a\r\r\n",
            "a\r\r\nb",
            "a\nb",
            "a\n\nb\n",
            "ab\nb",
            "b\na",
            "x\na\nb",
            "a\nb\na\nb\n",
            "\r\n\r\n",
        ];
        for old in texts {
            for new in texts {
                let mut rows: TextLines = logical_lines(old).map(str::to_owned).collect();
                sync_plain_lines(&mut rows, new);
                let want: Vec<String> = logical_lines(new).map(str::to_owned).collect();
                assert_eq!(rows, want, "{old:?} -> {new:?}");
            }
        }
    }

    #[test]
    fn logical_lines_match_editor_plain_lines() {
        for text in ["", "a", "a\n", "a\nb", "a\nb\n", "\n", "\n\n", "a\r\nb\r\n"] {
            let got: Vec<&str> = logical_lines(text).collect();
            let want = editor_plain_lines(text);
            assert_eq!(want, got, "{text:?}");
        }
    }

    #[test]
    fn a_frame_reads_a_hundred_thousand_lines_once() {
        let mut lines: Vec<String> = (0..100_000).map(|n| format!("let x{n} = 1;")).collect();
        lines[99_000] = "/* open".to_owned();
        let syntax = Syntax::of("a.rs");
        let mut metrics = EditorMetrics::default();
        metrics.sync_viewer(1, Some(1), &lines, 80);
        let widest = metrics.widest_line(&lines);
        assert_eq!(metrics.carry_before(syntax, &lines, 99_500), Carry::Block);
        let built = metrics.view.lines_read;
        for _frame in 0..10 {
            metrics.sync_viewer(1, Some(1), &lines, 80);
            assert_eq!(metrics.widest_line(&lines), widest);
            assert_eq!(metrics.carry_before(syntax, &lines, 99_500), Carry::Block);
        }
        assert!(metrics.view.lines_read - built < 10 * CARRY_STRIDE);

        // An edit reads the lines it changed and nothing else.
        let text = lines.join("\n");
        let mut edited = lines.clone();
        edited[5] = "x".repeat(200);
        let splice = LineSplice {
            head: 5,
            old_end: 6,
            new_end: 6,
        };
        let before = metrics.view.lines_read;
        metrics.apply_editor(2, &text, &edited, splice);
        assert_eq!(metrics.widest_line(&edited), 200);
        assert_eq!(metrics.view.lines_read - before, 1);
    }
}
