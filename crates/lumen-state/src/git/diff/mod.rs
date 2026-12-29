//! The diff viewer's model: a parsed unified diff of one file, the rows it
//! lays out as in split (side by side) or inline mode, change navigation, and the review notes
//! drawn between rows. Rows have fixed heights, so a window of a very large diff is found by a
//! binary search and only that window is ever built into elements.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use lumen_core::jobs::Job;

use lumen_editor::code_scan::{Carry, Syntax};

use super::notes::{NoteSide, ReviewNote};
use crate::authorship::{AuthorFilter, LineAuthor};

mod actions;
mod all;
mod compare;
mod intraline;
mod parse;

pub use all::DiffFile;
pub use compare::CompareText;
pub(crate) use compare::{matched_pairs, unified_diff};
pub(crate) use parse::{ParsedDiff, parse_diff};

/// Height of a hunk header row.
pub const HUNK_H: f32 = 28.0;
/// Height of a code row.
pub const LINE_H: f32 = 20.0;
/// Code row height of an editable diff in a split pane: each row is a press target there, and a
/// narrow pane stacks them too tightly below 24px.
const TARGET_LINE_H: f32 = 24.0;
/// Height of a saved review note under its line.
pub const NOTE_H: f32 = 60.0;
/// Height of the draft card where a note is typed.
pub const DRAFT_H: f32 = 108.0;
/// Height of a row that stands for folded unchanged lines.
pub const FOLD_H: f32 = 24.0;
/// Unchanged lines kept visible next to a change when unchanged regions are folded.
const FOLD_KEEP: usize = 3;
/// Fewer folded lines than this are shown instead of folded.
const FOLD_MIN: usize = 4;
/// Rows of the diff that may be read; more than this and the diff is cut with a notice.
pub(crate) const MAX_DIFF_BYTES: usize = 8 * 1024 * 1024;

/// What the diff compares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffSource {
    /// The index against `HEAD`.
    Staged,
    /// The working tree against the index.
    Unstaged,
    /// A file git does not track: all of it is new.
    Untracked,
    /// `HEAD` against the merge base with this ref.
    Branch(String),
    /// A commit against its first parent (the root commit against nothing).
    Commit(String),
    /// Two revisions against each other (a range of commits against its first parent).
    Range { from: String, to: String },
    /// An unsaved editor buffer against the file as it is on disk.
    Compare(std::sync::Arc<CompareText>),
    /// One file of the last chat turn: its checkpoint before and after.
    Turn(std::sync::Arc<CompareText>),
    /// Every changed file of the inner source; `Unstaged` means all uncommitted changes.
    All(Box<DiffSource>),
}

impl DiffSource {
    pub fn label(&self) -> String {
        match self {
            Self::Staged => "Staged".to_owned(),
            Self::Unstaged => "Changes".to_owned(),
            Self::Untracked => "Untracked".to_owned(),
            Self::Branch(base) => lumen_i18n::tr_with("korean.labels.vs", &[("base", base)]),
            Self::Commit(id) => id.get(..7).unwrap_or(id).to_owned(),
            Self::Compare(_) => lumen_i18n::tr("korean.browser.disk_vs_buffer"),
            Self::Turn(_) => lumen_i18n::tr("git.scope.last_turn"),
            Self::All(scope) => match **scope {
                Self::Unstaged => lumen_i18n::tr("editor_files.diff.all_files"),
                _ => scope.label(),
            },
            Self::Range { from, to } => format!(
                "{}..{}",
                from.get(..7).unwrap_or(from),
                to.get(..7).unwrap_or(to)
            ),
        }
    }
}

/// How the rows lay out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffLayout {
    /// Old on the left, new on the right.
    #[default]
    Split,
    /// One column: removed lines, then added lines.
    Inline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
    /// `\ No newline at end of file`.
    Meta,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHunk {
    /// The `@@ -a,b +c,d @@ context` line.
    pub header: String,
    /// Index of the hunk's first line in [`DiffView::lines`].
    pub first: usize,
    pub len: usize,
    /// Byte range of the hunk's text (header included) in the raw diff.
    pub raw: Range<usize>,
    pub added: u32,
    pub removed: u32,
}

/// One row of the laid-out diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffRow {
    Hunk(usize),
    /// An inline row: one line.
    Line(usize),
    /// A split row: the old side and the new side.
    Pair(Option<usize>, Option<usize>),
    /// A saved note (index into the notes of this file).
    Note(usize),
    /// The card where a note is being typed.
    Draft,
    /// The heading of one file of a combined diff: index into [`DiffView::files`].
    File(usize),
    /// A folded run of unchanged lines: range of indices into [`DiffView::lines`].
    Fold(usize, usize),
}

/// Where a diff is in loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffLoad {
    Loading,
    Ready,
    /// git printed no changes for the file.
    Empty,
    Binary,
    Failed(String),
}

/// Height a quote block of `quote` adds to a card.
pub(crate) fn quote_extra(quote: &str) -> f32 {
    let lines = quote.lines().count();
    if lines == 0 {
        0.0
    } else {
        lines as f32 * QUOTE_LINE_H + 8.0
    }
}

/// Height of one quoted code line.
pub const QUOTE_LINE_H: f32 = 15.0;

/// Where a note being typed goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraftAnchor {
    /// Last line of the draft's range; the card sits under it.
    pub line: usize,
    pub side: NoteSide,
    /// Number of the first line on `side`.
    pub number: u32,
    /// First line of the range (`line` again for a note on one line).
    pub from: usize,
    /// Number of the last line on `side` (`number` for a note on one line).
    pub end_number: u32,
    /// The note being edited: its card stays hidden while the draft card replaces it.
    pub edit: Option<u64>,
}

pub(crate) struct DiffJob {
    pub(crate) job: Job<Result<ParsedDiff, crate::git::GitError>>,
}

/// Before/after images of a changed binary image, with the chosen comparison mode.
#[derive(Clone, Debug)]
pub struct ImageDiff {
    pub mode: lumen_editor::image_compare::CompareMode,
    pub before: Option<lumen_editor::image_decode::DecodedImage>,
    pub after: Option<lumen_editor::image_decode::DecodedImage>,
    pub error: Option<String>,
}

/// The diff open in the Source Control tab.
pub struct DiffView {
    pub path: String,
    pub old_path: Option<String>,
    pub source: DiffSource,
    pub load: DiffLoad,
    pub layout: DiffLayout,
    /// Before/after images when the changed file is a decodable raster image.
    pub image: Option<ImageDiff>,
    /// The raw output of git, what hunk ranges point into.
    pub(crate) raw: String,
    /// File header lines (everything before the first hunk): the start of every hunk's patch.
    pub(crate) header: String,
    /// Header facts worth a line ("new file", "renamed from a").
    pub summary: Vec<String>,
    pub lines: Vec<DiffLine>,
    pub hunks: Vec<DiffHunk>,
    /// The diff was cut at `MAX_DIFF_BYTES`.
    pub truncated: bool,
    /// Show the whole file with unchanged regions folded instead of hunks with three lines of context.
    pub full_file: bool,
    /// Wrap long code lines to the column width; unwrapped, the code scrolls sideways.
    pub wrap: bool,
    /// Ask git to ignore whitespace changes.
    pub ignore_ws: bool,
    /// Sections of a combined diff; empty for a single file.
    pub files: Vec<DiffFile>,
    /// Changed columns of paired removed and added lines, by line index.
    pub intra: HashMap<usize, Vec<Range<usize>>>,
    /// What each line starts inside of (a block comment, a multi-line string).
    pub carry: Vec<Carry>,
    /// Columns of the longest line, for the sideways scroll extent.
    pub max_cols: usize,
    /// Folded runs the user expanded, keyed by their first line index.
    pub expanded: HashSet<usize>,
    /// Column counts of the inline and split layouts as last reported by the view.
    pub(crate) wrap_metrics: Cell<(usize, usize)>,
    /// Columns the current rows were measured with (0 when wrapping is off).
    /// Columns the current rows were measured with (0 when wrapping is off).
    pub layout_cols: usize,
    /// Height of one code row.
    pub line_h: f32,
    /// The view found the pane too narrow for two columns of code.
    narrow: Cell<bool>,
    /// The layout `rows` were built for.
    built: DiffLayout,
    pub rows: Vec<DiffRow>,
    /// Top of each row, plus the total height at the end.
    pub(crate) offsets: Vec<f32>,
    /// Row index of the first row of each change block.
    pub(crate) changes: Vec<usize>,
    pub(crate) cursor: Option<usize>,
    pub scroll: f32,
    pub(crate) view_h: Cell<f32>,
    /// The line the user clicked last (Cmd+Shift+A adds a note there).
    pub selected: Option<usize>,
    pub draft: Option<DraftAnchor>,
    /// Extra height of each note card for its quoted code (`rebuild` fills it).
    pub note_extra: Vec<f32>,
    /// Extra height of the draft card for the code it quotes.
    pub draft_extra: f32,
    pub(crate) job: Option<DiffJob>,
    /// A note to bring into view once the rows are laid out (a jump from the notes list).
    pub(crate) reveal_note: Option<u64>,
    /// Digits of the largest line number (width of the number gutters).
    pub number_digits: usize,
    /// Who wrote each changed line, by line index; empty when nothing is known.
    pub authors: HashMap<usize, LineAuthor>,
    /// Which author's changes are shown.
    pub author_filter: AuthorFilter,
}

impl std::fmt::Debug for DiffView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiffView")
            .field("path", &self.path)
            .field("source", &self.source)
            .field("load", &self.load)
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

impl DiffView {
    pub(crate) fn new(
        path: &str,
        old_path: Option<&str>,
        source: DiffSource,
        layout: DiffLayout,
    ) -> Self {
        Self {
            path: path.to_owned(),
            old_path: old_path.map(str::to_owned),
            source,
            load: DiffLoad::Loading,
            layout,
            image: None,
            raw: String::new(),
            header: String::new(),
            summary: Vec::new(),
            lines: Vec::new(),
            hunks: Vec::new(),
            truncated: false,
            full_file: false,
            wrap: false,
            ignore_ws: false,
            files: Vec::new(),
            intra: HashMap::new(),
            carry: Vec::new(),
            max_cols: 0,
            expanded: HashSet::new(),
            wrap_metrics: Cell::new((0, 0)),
            layout_cols: 0,
            line_h: LINE_H,
            narrow: Cell::new(false),
            built: DiffLayout::Inline,
            rows: Vec::new(),
            offsets: vec![0.0],
            changes: Vec::new(),
            cursor: None,
            scroll: 0.0,
            view_h: Cell::new(0.0),
            selected: None,
            note_extra: Vec::new(),
            draft_extra: 0.0,
            draft: None,
            job: None,
            reveal_note: None,
            number_digits: 1,
            authors: HashMap::new(),
            author_filter: AuthorFilter::All,
        }
    }

    /// A diff built from a patch text (hunks onward) that is already in hand, laid out in
    /// `layout` without notes: the pull request page shows one per file.
    pub fn from_patch(
        path: &str,
        old_path: Option<&str>,
        source: DiffSource,
        layout: DiffLayout,
        patch: String,
    ) -> Self {
        let parsed = parse_diff(patch);
        let mut view = Self::new(path, old_path, source, layout);
        view.summary = parsed.summary;
        view.header = parsed.header;
        view.raw = parsed.raw;
        view.lines = parsed.lines;
        view.hunks = parsed.hunks;
        view.truncated = parsed.truncated;
        view.files = parsed.files;
        view.load = if parsed.binary {
            DiffLoad::Binary
        } else if view.hunks.is_empty() {
            DiffLoad::Empty
        } else {
            DiffLoad::Ready
        };
        view.rebuild(&[]);
        view
    }

    /// The author of changed line `line`, when the diff has any authorship to show.
    pub fn author_of(&self, line: usize) -> Option<LineAuthor> {
        self.authors.get(&line).copied()
    }

    /// Changed lines per author: agent, user, unknown.
    pub fn author_counts(&self) -> (usize, usize, usize) {
        self.authors
            .values()
            .fold((0, 0, 0), |(a, h, u), author| match author {
                LineAuthor::Agent => (a + 1, h, u),
                LineAuthor::Human => (a, h + 1, u),
                LineAuthor::Unknown => (a, h, u + 1),
            })
    }

    /// Whether changed line `line` passes the author filter.
    pub fn filter_admits(&self, line: usize) -> bool {
        self.author_of(line)
            .is_none_or(|author| self.author_filter.admits(author))
    }

    /// The patch text the view was built from.
    pub fn raw_patch(&self) -> &str {
        &self.raw
    }

    /// Total height of the rows.
    pub fn content_h(&self) -> f32 {
        self.offsets.last().copied().unwrap_or(0.0)
    }

    /// The view reports the window it shows the rows in.
    pub fn report_view_h(&self, view_h: f32) {
        if view_h.is_finite() && view_h > 0.0 {
            self.view_h.set(view_h);
        }
    }

    fn max_scroll(&self) -> f32 {
        (self.content_h() - self.view_h.get()).max(0.0)
    }

    pub(crate) fn scroll_by(&mut self, dy: f32) {
        self.scroll = (self.scroll + dy).clamp(0.0, self.max_scroll());
    }

    /// Top of row `index`.
    pub fn row_top(&self, index: usize) -> f32 {
        self.offsets.get(index).copied().unwrap_or(0.0)
    }

    pub fn row_height(&self, index: usize) -> f32 {
        self.row_top(index + 1) - self.row_top(index)
    }

    /// Rows that intersect the window `[top, top + height)`.
    pub fn window(&self, top: f32, height: f32) -> Range<usize> {
        if self.rows.is_empty() {
            return 0..0;
        }
        let first = self
            .offsets
            .partition_point(|&y| y <= top)
            .saturating_sub(1);
        let last = self.offsets.partition_point(|&y| y < top + height);
        first.min(self.rows.len())..last.min(self.rows.len())
    }

    /// Number of change blocks.
    pub fn change_count(&self) -> usize {
        self.changes.len()
    }

    /// The change block the navigation is on (1-based), if it has moved.
    pub fn change_position(&self) -> Option<usize> {
        self.cursor.map(|c| c + 1)
    }

    pub fn hunk_actions_allowed(&self) -> bool {
        !self.truncated
            && !self.full_file
            && !self.ignore_ws
            && matches!(self.source, DiffSource::Staged | DiffSource::Unstaged)
    }

    /// The view reports the code column counts of the inline and split layouts.
    pub fn report_wrap_metrics(&self, inline_cols: usize, half_cols: usize) {
        self.wrap_metrics.set((inline_cols, half_cols));
    }

    /// Below this width a column of a split diff shows too little code to read.
    pub const SPLIT_SIDE_MIN: f32 = 320.0;

    /// The view reports the pane width: a narrow pane draws the unified diff whatever was chosen.
    pub fn report_pane_width(&self, width: f32) {
        self.narrow.set((width - 1.0) / 2.0 < Self::SPLIT_SIDE_MIN);
    }

    /// The layout the rows are drawn in.
    pub fn shown_layout(&self) -> DiffLayout {
        if self.narrow.get() {
            DiffLayout::Inline
        } else {
            self.layout
        }
    }

    /// Whether the rows must be laid out again after the pane changed width.
    pub(crate) fn layout_stale(&self) -> bool {
        !self.rows.is_empty() && self.built != self.shown_layout()
    }

    /// The number of `line` on `side`, when it has one there.
    pub(crate) fn number_on(&self, side: NoteSide, line: usize) -> Option<u32> {
        let l = self.lines.get(line)?;
        match (side, l.kind) {
            (_, LineKind::Meta) => None,
            (NoteSide::Old, LineKind::Removed) => l.old,
            (NoteSide::Old, LineKind::Context) => l.old,
            (NoteSide::Old, LineKind::Added) => None,
            (NoteSide::New, LineKind::Removed) => None,
            (NoteSide::New, _) => l.new,
        }
    }

    /// First and last line of `a..=b` (either order) that have a number on `side`.
    pub(crate) fn range_bounds(
        &self,
        side: NoteSide,
        a: usize,
        b: usize,
    ) -> Option<(usize, usize)> {
        let (lo, hi) = (a.min(b), a.max(b));
        let mut found = (lo..=hi).filter(|i| self.number_on(side, *i).is_some());
        let first = found.next()?;
        let last = found.last().unwrap_or(first);
        Some((first, last))
    }

    /// The code of the lines `from..=to` that have a number on `side`, as a quote of at most
    /// four lines; empty for a single line.
    pub fn range_quote(&self, side: NoteSide, from: usize, to: usize) -> String {
        if from >= to {
            return String::new();
        }
        let lines: Vec<&str> = (from..=to)
            .filter(|i| self.number_on(side, *i).is_some())
            .map(|i| self.lines[i].text.as_str())
            .collect();
        if lines.len() < 2 {
            return String::new();
        }
        let max = crate::git::notes::QUOTE_LINES;
        let mut out: Vec<String> = lines.iter().take(max).map(|l| (*l).to_owned()).collect();
        if lines.len() > max {
            out.push("…".to_owned());
        }
        out.join("\n")
    }

    /// Whether `line` lies inside the range of the draft or of a saved note.
    pub fn in_draft_range(&self, line: usize) -> bool {
        self.draft
            .is_some_and(|d| d.from != d.line && line >= d.from && line <= d.line)
    }

    /// Columns the current layout wraps at, as last reported by the view; 0 until reported.
    pub(crate) fn active_cols(&self) -> usize {
        let (inline, half) = self.wrap_metrics.get();
        match self.shown_layout() {
            DiffLayout::Inline => inline,
            DiffLayout::Split => half,
        }
    }

    /// Folded unchanged lines of `lines[start..end]` expand.
    pub(crate) fn expand_fold(&mut self, start: usize) {
        self.expanded.insert(start);
    }

    /// The path a line belongs to (of a combined diff, its file section).
    pub fn line_path(&self, line: usize) -> &str {
        let hunk = self.hunks.partition_point(|h| h.first <= line);
        self.files
            .iter()
            .rev()
            .find(|f| f.hunk_count > 0 && f.first_hunk < hunk)
            .map_or(self.path.as_str(), |f| f.path.as_str())
    }

    /// Lexical state at the start of every line. Each hunk starts outside of any construct;
    /// the old and new sides advance apart.
    fn scan_carry(&self) -> Vec<Carry> {
        let mut out = vec![Carry::None; self.lines.len()];
        for hunk in &self.hunks {
            let syntax = Syntax::of(self.line_path(hunk.first));
            let (mut old, mut new) = (Carry::None, Carry::None);
            for i in hunk.first..(hunk.first + hunk.len).min(self.lines.len()) {
                let line = &self.lines[i];
                match line.kind {
                    LineKind::Removed => {
                        out[i] = old;
                        old = syntax.advance(old, &line.text);
                    }
                    LineKind::Added => {
                        out[i] = new;
                        new = syntax.advance(new, &line.text);
                    }
                    LineKind::Context => {
                        out[i] = new;
                        old = syntax.advance(old, &line.text);
                        new = syntax.advance(new, &line.text);
                    }
                    LineKind::Meta => {}
                }
            }
        }
        out
    }

    /// Lay the rows out again for the current layout, notes and draft.
    pub(crate) fn rebuild(&mut self, notes: &[&ReviewNote]) {
        let largest = self
            .lines
            .iter()
            .flat_map(|l| [l.old, l.new])
            .flatten()
            .max()
            .unwrap_or(1);
        self.number_digits = largest.to_string().len().max(2);
        let mut anchored: HashMap<usize, Vec<usize>> = HashMap::new();
        let by_new: HashMap<u32, usize> = self
            .lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                l.new
                    .filter(|_| l.kind != LineKind::Removed)
                    .map(|n| (n, i))
            })
            .collect();
        let by_old: HashMap<u32, usize> = self
            .lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                l.old
                    .filter(|_| l.kind == LineKind::Removed)
                    .map(|n| (n, i))
            })
            .collect();
        self.note_extra = notes.iter().map(|n| quote_extra(&n.quote)).collect();
        self.draft_extra = self.draft.map_or(0.0, |d| {
            let quote = self.range_quote(d.side, d.from, d.line);
            quote_extra(&quote)
        });
        for (index, note) in notes.iter().enumerate() {
            let last = note.last_line();
            let at = match note.side {
                NoteSide::New => by_new.get(&last),
                NoteSide::Old => by_old.get(&last),
            };
            if let Some(line) = at {
                anchored.entry(*line).or_default().push(index);
            }
        }
        self.carry = self.scan_carry();
        self.intra = intraline::intraline(&self.lines);
        self.max_cols = self
            .lines
            .iter()
            .map(|l| {
                // Hidden characters are drawn spelled out, so they take more columns.
                lumen_core::visible::reveal(&l.text)
                    .chars()
                    .map(|c| if c == '\t' { 4 } else { 1 })
                    .sum()
            })
            .max()
            .unwrap_or(0);
        let mut rows = Vec::with_capacity(self.lines.len() + self.hunks.len());
        let mut files = self.files.iter().enumerate().peekable();
        for (h, hunk) in self.hunks.iter().enumerate() {
            // Files without hunks (binary, mode only) still get their heading.
            while let Some((f, _)) = files.next_if(|(_, file)| file.first_hunk <= h) {
                rows.push(DiffRow::File(f));
            }
            let filtered = self.author_filter != AuthorFilter::All
                && !(hunk.first..hunk.first + hunk.len)
                    .any(|i| self.author_of(i).is_some() && self.filter_admits(i));
            if filtered {
                continue;
            }
            rows.push(DiffRow::Hunk(h));
            let range = hunk.first..hunk.first + hunk.len;
            match self.shown_layout() {
                DiffLayout::Inline => {
                    for i in range {
                        rows.push(DiffRow::Line(i));
                        self.push_attachments(&mut rows, &anchored, &[i]);
                    }
                }
                DiffLayout::Split => self.split_hunk(&mut rows, &anchored, range),
            }
        }
        rows.extend(files.map(|(f, _)| DiffRow::File(f)));
        if self.full_file {
            let blocked: HashSet<usize> = anchored
                .keys()
                .copied()
                .chain(self.draft.map(|d| d.line))
                .collect();
            rows = self.fold_context(rows, &blocked);
        }
        self.built = self.shown_layout();
        self.layout_cols = if self.wrap { self.active_cols() } else { 0 };
        self.rows = rows;
        self.measure();
        if let Some(id) = self.reveal_note.take()
            && let Some(index) = notes.iter().position(|n| n.id == id)
            && let Some(row) = self.rows.iter().position(|r| *r == DiffRow::Note(index))
        {
            self.scroll = (self.row_top(row) - LINE_H * 4.0).clamp(0.0, self.max_scroll());
        }
    }

    fn push_attachments(
        &self,
        rows: &mut Vec<DiffRow>,
        anchored: &HashMap<usize, Vec<usize>>,
        lines: &[usize],
    ) {
        for line in lines {
            for note in anchored.get(line).into_iter().flatten() {
                rows.push(DiffRow::Note(*note));
            }
        }
        if self.draft.is_some_and(|d| lines.contains(&d.line)) {
            rows.push(DiffRow::Draft);
        }
    }

    /// Pair the removed and added lines of a hunk: the n-th removed line of a run sits beside the
    /// n-th added line that follows it; context lines sit on both sides.
    fn split_hunk(
        &self,
        rows: &mut Vec<DiffRow>,
        anchored: &HashMap<usize, Vec<usize>>,
        range: Range<usize>,
    ) {
        let mut i = range.start;
        while i < range.end {
            match self.lines[i].kind {
                LineKind::Context => {
                    rows.push(DiffRow::Pair(Some(i), Some(i)));
                    self.push_attachments(rows, anchored, &[i]);
                    i += 1;
                }
                LineKind::Meta => {
                    rows.push(DiffRow::Pair(Some(i), Some(i)));
                    i += 1;
                }
                LineKind::Removed | LineKind::Added => {
                    let removed_end = (i..range.end)
                        .find(|&k| self.lines[k].kind != LineKind::Removed)
                        .unwrap_or(range.end);
                    let added_end = (removed_end..range.end)
                        .find(|&k| self.lines[k].kind != LineKind::Added)
                        .unwrap_or(range.end);
                    let (removed, added) = (i..removed_end, removed_end..added_end);
                    for k in 0..removed.len().max(added.len()) {
                        let left = removed.clone().nth(k);
                        let right = added.clone().nth(k);
                        rows.push(DiffRow::Pair(left, right));
                        let attached: Vec<usize> = left.into_iter().chain(right).collect();
                        self.push_attachments(rows, anchored, &attached);
                    }
                    i = added_end.max(i + 1);
                }
            }
        }
    }

    /// Wrap a code line into chunks of at most `cols` characters (tabs expand to four spaces),
    /// breaking after whitespace near the edge when the line has any.
    pub fn chunks(text: &str, cols: usize) -> Vec<String> {
        let expanded = text.replace('\t', "    ");
        if cols == 0 {
            return vec![expanded];
        }
        let cols = cols.max(1);
        let chars: Vec<char> = expanded.chars().collect();
        if chars.is_empty() {
            return vec![String::new()];
        }
        // Columns each character is drawn in: more than one where a hidden one is spelled out.
        let widths = lumen_core::visible::shown_widths(&expanded);
        let fit = |start: usize| match &widths {
            None => (start + cols).min(chars.len()),
            Some(widths) => {
                let mut used = 0;
                let mut end = start;
                while end < chars.len() && (used + widths[end] <= cols || end == start) {
                    used += widths[end];
                    end += 1;
                }
                end
            }
        };
        let mut out = Vec::new();
        let mut start = 0;
        while start < chars.len() {
            let end = fit(start);
            if end == chars.len() {
                out.push(chars[start..end].iter().collect());
                break;
            }
            let half = start + (end - start) / 2;
            let cut = (half..end)
                .rev()
                .find(|&index| chars[index].is_whitespace())
                .map_or(end, |index| index + 1);
            out.push(chars[start..cut].iter().collect());
            start = cut;
        }
        out
    }

    fn wrapped_rows(&self, line: Option<usize>) -> usize {
        match (self.wrap, line, self.layout_cols) {
            (true, Some(i), cols) if cols > 0 => Self::chunks(&self.lines[i].text, cols).len(),
            _ => 1,
        }
    }

    /// Replace long runs of unchanged context rows with a single fold row. Runs that hold a note
    /// or the draft are left open, and a fold the user expanded stays open.
    fn fold_context(&self, rows: Vec<DiffRow>, blocked: &HashSet<usize>) -> Vec<DiffRow> {
        let changed: Vec<usize> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| matches!(l.kind, LineKind::Added | LineKind::Removed))
            .map(|(i, _)| i)
            .collect();
        let (Some(&first_change), Some(&last_change)) = (changed.first(), changed.last()) else {
            return rows;
        };
        let context_line = |row: DiffRow| -> Option<usize> {
            match (self.shown_layout(), row) {
                (DiffLayout::Inline, DiffRow::Line(i)) => Some(i),
                (DiffLayout::Split, DiffRow::Pair(Some(a), Some(b))) if a == b => Some(a),
                _ => None,
            }
        };
        let mut out = Vec::with_capacity(rows.len());
        let mut i = 0;
        while i < rows.len() {
            let Some(first) = context_line(rows[i]) else {
                out.push(rows[i]);
                i += 1;
                continue;
            };
            let mut j = i + 1;
            let mut last = first;
            while j < rows.len() {
                let Some(line) = context_line(rows[j]) else {
                    break;
                };
                if line != last + 1
                    || self
                        .lines
                        .get(line)
                        .is_none_or(|l| l.kind != LineKind::Context)
                {
                    break;
                }
                last = line;
                j += 1;
            }
            let leading = last < first_change;
            let trailing = first > last_change;
            let (fold_start, fold_end, keep_before, keep_after) = if leading {
                let end = (last + 1).saturating_sub(FOLD_KEEP);
                (first, end, 0, (last + 1 - end).min(j - i))
            } else if trailing {
                let start = first + FOLD_KEEP;
                (start, last + 1, (start - first).min(j - i), 0)
            } else {
                let start = first + FOLD_KEEP;
                let end = (last + 1).saturating_sub(FOLD_KEEP);
                (start, end, FOLD_KEEP.min(j - i), FOLD_KEEP.min(j - i))
            };
            let fold_len = fold_end.saturating_sub(fold_start);
            let has_blocked = (first..=last).any(|line| blocked.contains(&line));
            if fold_len >= FOLD_MIN && !has_blocked && !self.expanded.contains(&fold_start) {
                out.extend_from_slice(&rows[i..i + keep_before]);
                out.push(DiffRow::Fold(fold_start, fold_end));
                let tail = keep_after.min(j - i - keep_before);
                out.extend_from_slice(&rows[j - tail..j]);
            } else {
                out.extend_from_slice(&rows[i..j]);
            }
            i = j;
        }
        out
    }

    fn measure(&mut self) {
        let mut offsets = Vec::with_capacity(self.rows.len() + 1);
        let mut y = 0.0_f32;
        offsets.push(y);
        for row in &self.rows {
            y += match *row {
                DiffRow::Hunk(_) | DiffRow::File(_) => HUNK_H,
                DiffRow::Line(i) => self.wrapped_rows(Some(i)) as f32 * self.line_h,
                DiffRow::Pair(a, b) => {
                    self.wrapped_rows(a).max(self.wrapped_rows(b)) as f32 * self.line_h
                }
                DiffRow::Note(i) => NOTE_H + self.note_extra.get(i).copied().unwrap_or(0.0),
                DiffRow::Draft => DRAFT_H + self.draft_extra,
                DiffRow::Fold(..) => FOLD_H,
            };
            offsets.push(y);
        }
        self.offsets = offsets;
        self.changes = self.change_blocks();
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    fn row_changed(&self, row: DiffRow) -> bool {
        let changed = |i: Option<usize>| {
            i.is_some_and(|i| {
                matches!(self.lines[i].kind, LineKind::Added | LineKind::Removed)
                    && self.filter_admits(i)
            })
        };
        match row {
            DiffRow::Line(i) => changed(Some(i)),
            DiffRow::Pair(a, b) => changed(a) || changed(b),
            _ => false,
        }
    }

    fn change_blocks(&self) -> Vec<usize> {
        let mut blocks = Vec::new();
        let mut inside = false;
        for (index, row) in self.rows.iter().enumerate() {
            let changed = self.row_changed(*row);
            if changed && !inside {
                blocks.push(index);
            }
            inside = changed;
        }
        blocks
    }

    /// Move to the next (`forward`) or previous change block, wrapping at the ends, and scroll it
    /// into view a few rows below the top.
    pub fn go_to_change(&mut self, forward: bool) {
        if self.changes.is_empty() {
            return;
        }
        let top = self.scroll;
        let window = self.view_h.get().max(LINE_H * 6.0);
        // The block the last jump went to still counts as current while it is on screen.
        let here = self.cursor.filter(|c| {
            self.changes.get(*c).is_some_and(|row| {
                let y = self.row_top(*row);
                y >= top - LINE_H && y < top + window
            })
        });
        let next = match (here, forward) {
            (Some(c), true) => (c + 1) % self.changes.len(),
            (Some(c), false) => (c + self.changes.len() - 1) % self.changes.len(),
            (None, true) => self
                .changes
                .iter()
                .position(|row| self.row_top(*row) > top + LINE_H)
                .unwrap_or(0),
            (None, false) => self
                .changes
                .iter()
                .rposition(|row| self.row_top(*row) < top - 1.0)
                .unwrap_or(self.changes.len() - 1),
        };
        self.cursor = Some(next);
        let row = self.changes[next];
        let target = (self.row_top(row) - LINE_H * 3.0).clamp(0.0, self.max_scroll());
        // Rest on a row edge, so a hunk header never sits half under the toolbar.
        let cut = (0..self.rows.len())
            .map(|index| (self.row_top(index), self.row_height(index)))
            .find(|(y, h)| *y < target && y + h > target);
        self.scroll = cut.map_or(target, |(y, _)| y);
    }

    /// The text of line `index` as it reads in the file.
    pub fn line_text(&self, index: usize) -> &str {
        self.lines.get(index).map_or("", |l| l.text.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "diff --git a/f.rs b/f.rs\n--- a/f.rs\n+++ b/f.rs\n@@ -1,6 +1,7 @@\n keep\n-old one\n-old two\n+new one\n+new two\n+new three\n tail\n more\n@@ -30,3 +31,3 @@\n ctx\n-gone\n+here\n end\n";

    fn view(layout: DiffLayout) -> DiffView {
        let parsed = parse_diff(FIXTURE.to_owned());
        let mut view = DiffView::new("f.rs", None, DiffSource::Unstaged, layout);
        view.lines = parsed.lines;
        view.hunks = parsed.hunks;
        view.load = DiffLoad::Ready;
        view.rebuild(&[]);
        view
    }

    #[test]
    fn split_pairs_runs_of_removed_and_added_lines() {
        let split = view(DiffLayout::Split);
        let pairs: Vec<(Option<usize>, Option<usize>)> = split
            .rows
            .iter()
            .filter_map(|r| match r {
                DiffRow::Pair(a, b) => Some((*a, *b)),
                _ => None,
            })
            .collect();
        // keep | two removed beside three added | tail | more | ctx | gone beside here | end
        assert_eq!(pairs.len(), 1 + 3 + 2 + 1 + 1 + 1);
        assert_eq!(pairs[1], (Some(1), Some(3)));
        assert_eq!(pairs[2], (Some(2), Some(4)));
        // The third added line has nothing opposite.
        assert_eq!(pairs[3], (None, Some(5)));
    }

    #[test]
    fn inline_lists_every_line_once_after_its_hunk_header() {
        let inline = view(DiffLayout::Inline);
        assert_eq!(inline.rows.len(), inline.hunks.len() + inline.lines.len());
        assert_eq!(inline.rows[0], DiffRow::Hunk(0));
    }

    #[test]
    fn change_blocks_and_navigation_wrap() {
        let mut split = view(DiffLayout::Split);
        assert_eq!(split.change_count(), 2);
        split.report_view_h(100.0);
        split.go_to_change(true);
        assert_eq!(split.change_position(), Some(1));
        split.go_to_change(true);
        assert_eq!(split.change_position(), Some(2));
        split.go_to_change(true);
        assert_eq!(
            split.change_position(),
            Some(1),
            "wraps to the first change"
        );
        split.go_to_change(false);
        assert_eq!(split.change_position(), Some(2), "and back to the last");
    }

    #[test]
    fn hidden_characters_wrap_at_the_width_they_are_drawn_in() {
        // Each override is drawn as `‹U+202E›`, eight columns.
        let chunks = DiffView::chunks("ab\u{202E}\u{202E}cd", 10);
        assert_eq!(chunks, ["ab\u{202E}", "\u{202E}cd"]);
    }

    #[test]
    fn chunks_wrap_long_lines_and_prefer_whitespace() {
        let words = DiffView::chunks("alpha beta gamma delta", 12);
        assert_eq!(words, ["alpha beta ", "gamma delta"]);
        let hard = DiffView::chunks(&"x".repeat(25), 10);
        assert_eq!(hard.len(), 3);
        assert_eq!(hard.iter().map(String::len).sum::<usize>(), 25);
        assert_eq!(DiffView::chunks("a\tb", 8), ["a    b"]);
    }

    #[test]
    fn window_finds_only_the_rows_on_screen() {
        let split = view(DiffLayout::Split);
        let all = split.window(0.0, split.content_h());
        assert_eq!(all, 0..split.rows.len());
        let one = split.window(HUNK_H + LINE_H * 2.0, 1.0);
        assert_eq!(one.len(), 1);
    }
}
