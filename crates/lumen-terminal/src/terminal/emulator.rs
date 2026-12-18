//! The screen model: an `alacritty_terminal` [`Term`] plus the escape-sequence parser that feeds
//! it, and the snapshot the UI draws.
//!
//! Nothing here touches a PTY or a thread, so the escape-sequence corpus tests drive it
//! directly. [`super::TerminalSession`] puts it behind a lock shared with the PTY reader.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, GridCell, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, Osc52, Term, TermDamage, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape as VteCursorShape, Processor};

use super::cells::{Highlight, TerminalCell, terminal_cell_from};
use super::input::InputModes;
use super::search::{TerminalLink, TerminalMatch};

/// Memory the scrollback of one terminal may use. A cell is `size_of::<Cell>()` bytes, so the history length
/// follows from the width (see [`history_lines_for`]): 10k rows at 120 columns.
pub const SCROLLBACK_BYTES: usize = 40 << 20;
const MIN_HISTORY_LINES: usize = 1_000;
const MAX_HISTORY_LINES: usize = 10_000;

/// History rows that fit [`SCROLLBACK_BYTES`] at `cols` columns.
pub fn history_lines_for(cols: u16) -> usize {
    let row_bytes = usize::from(cols.max(1)) * size_of::<Cell>();
    (SCROLLBACK_BYTES / row_bytes).clamp(MIN_HISTORY_LINES, MAX_HISTORY_LINES)
}

/// Forwards what the emulation wants from the outside world (replies to queries, title,
/// clipboard, bell) to the owner of the [`Emulator`].
pub(super) struct Listener(Sender<Event>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

#[derive(Clone, Copy)]
struct GridSize {
    rows: usize,
    cols: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

fn config_for(cols: u16) -> Config {
    Config {
        scrolling_history: history_lines_for(cols),
        // A program may put text on the clipboard (tmux, vim over ssh); it may never read it.
        osc52: Osc52::OnlyCopy,
        ..Config::default()
    }
}

/// Cursor shapes the UI draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Beam,
    HollowBlock,
}

/// The cursor as drawn on the viewed screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorView {
    pub row: u16,
    pub col: u16,
    pub shape: CursorShape,
}

/// One frame of the terminal: the viewed cells with selection/search/hover marked, the cursor
/// and where the view sits in the history.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub rows: u16,
    pub cols: u16,
    /// One shared row per screen row. A row nothing touched since the previous snapshot is the
    /// same allocation, so a frame costs refcount bumps, not a copy of the grid.
    pub cells: Vec<Arc<[TerminalCell]>>,
    /// `None` while the program hides it or the view is scrolled into the history.
    pub cursor: Option<CursorView>,
    /// Rows the view is scrolled back from the live screen.
    pub offset: usize,
    /// Rows of history above the live screen.
    pub history: usize,
    pub modes: InputModes,
}

/// Search hits and the hovered link, marked onto a [`Snapshot`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Overlay<'a> {
    pub matches: &'a [TerminalMatch],
    /// Index into `matches` of the hit the search bar is on.
    pub current: Option<usize>,
    pub hover: Option<&'a TerminalLink>,
}

/// How a drag selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectKind {
    /// Character by character.
    Simple,
    /// Whole words (double click).
    Word,
    /// Whole lines (triple click).
    Line,
    /// A rectangle.
    Block,
}

impl From<SelectKind> for SelectionType {
    fn from(kind: SelectKind) -> Self {
        match kind {
            SelectKind::Simple => Self::Simple,
            SelectKind::Word => Self::Semantic,
            SelectKind::Line => Self::Lines,
            SelectKind::Block => Self::Block,
        }
    }
}

/// A snapshot row built from the grid alone, valid while `stamp` is unchanged.
struct CachedRow {
    stamp: u64,
    offset: usize,
    cells: Arc<[TerminalCell]>,
}

pub(super) struct Emulator {
    pub(super) term: Term<Listener>,
    processor: Processor,
    events: Receiver<Event>,
    /// Bumped for every change; `stamps[row]` is the value of the last change to live row `row`.
    clock: u64,
    stamps: Vec<u64>,
    /// Last change that may have touched any row (resize, history scrolling, full damage).
    all_changed: u64,
    cache: Vec<Option<CachedRow>>,
}

impl Emulator {
    pub(super) fn new(rows: u16, cols: u16) -> Self {
        let (tx, events) = mpsc::channel();
        let size = GridSize {
            rows: usize::from(rows),
            cols: usize::from(cols),
        };
        Self {
            term: Term::new(config_for(cols), &size, Listener(tx)),
            processor: Processor::new(),
            events,
            clock: 1,
            stamps: vec![0; usize::from(rows)],
            all_changed: 1,
            cache: Vec::new(),
        }
    }

    /// Parse `bytes` into the screen.
    pub(super) fn feed(&mut self, bytes: &[u8]) {
        // alacritty_terminal 0.26 `clear_screen(All)` on an empty viewport with no history
        // scans to line 0 instead of finding nothing and pushes one blank line into the
        // scrollback. ED2 on a blank screen is a no-op, so drop that phantom line.
        let blank_clear = self.term.history_size() == 0 && self.viewport_is_empty();
        self.processor.advance(&mut self.term, bytes);
        if blank_clear && self.term.history_size() == 1 && self.line_is_empty(Line(-1)) {
            self.term.grid_mut().clear_history();
        }
        self.absorb_damage();
    }

    fn line_is_empty(&self, line: Line) -> bool {
        let row = &self.term.grid()[line];
        (0..self.term.columns()).all(|col| GridCell::is_empty(&row[Column(col)]))
    }

    fn viewport_is_empty(&self) -> bool {
        (0..self.term.screen_lines()).all(|row| {
            let line = Line(i32::try_from(row).unwrap_or(i32::MAX));
            self.line_is_empty(line)
        })
    }

    /// Move the term's damage record into the per-row change stamps.
    fn absorb_damage(&mut self) {
        self.clock += 1;
        let clock = self.clock;
        let mut full = false;
        match self.term.damage() {
            TermDamage::Full => full = true,
            TermDamage::Partial(lines) => {
                for bounds in lines.filter(|bounds| bounds.is_damaged()) {
                    if let Some(stamp) = self.stamps.get_mut(bounds.line) {
                        *stamp = clock;
                    }
                }
            }
        }
        self.term.reset_damage();
        if full {
            self.all_changed = clock;
        }
    }

    /// Apply a synchronized update (DECSET 2026) the program never ended. True when the screen
    /// changed.
    pub(super) fn flush_expired_sync(&mut self) -> bool {
        let due = self
            .processor
            .sync_timeout()
            .sync_timeout()
            .is_some_and(|deadline| Instant::now() >= deadline);
        if due {
            self.processor.stop_sync(&mut self.term);
            self.absorb_damage();
        }
        due
    }

    /// Events raised since the last call (replies, title, clipboard, bell).
    pub(super) fn take_events(&mut self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    pub(super) fn resize(&mut self, rows: u16, cols: u16) {
        let size = GridSize {
            rows: usize::from(rows),
            cols: usize::from(cols),
        };
        self.term.resize(size);
        self.term.set_options(config_for(cols));
        self.stamps = vec![0; usize::from(rows)];
        self.cache.clear();
        self.absorb_damage();
        self.all_changed = self.clock;
    }

    pub(super) fn rows(&self) -> u16 {
        u16::try_from(self.term.screen_lines()).unwrap_or(u16::MAX)
    }

    pub(super) fn cols(&self) -> u16 {
        u16::try_from(self.term.columns()).unwrap_or(u16::MAX)
    }

    pub(super) fn modes(&self) -> InputModes {
        InputModes::from_term(*self.term.mode())
    }

    pub(super) fn offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    pub(super) fn history(&self) -> usize {
        self.term.history_size()
    }

    pub(super) fn scroll(&mut self, scroll: Scroll) {
        self.term.scroll_display(scroll);
        self.absorb_damage();
    }

    /// Grid point of cell (`row`, `col`) of the viewed screen.
    pub(super) fn point_at(&self, row: u16, col: u16) -> Point {
        let line = i32::from(row) - i32::try_from(self.offset()).unwrap_or(i32::MAX);
        let col = usize::from(col).min(self.term.columns().saturating_sub(1));
        Point::new(Line(line), Column(col))
    }

    pub(super) fn select_start(&mut self, row: u16, col: u16, right_half: bool, kind: SelectKind) {
        let point = self.point_at(row, col);
        self.term.selection = Some(Selection::new(kind.into(), point, side(right_half)));
    }

    pub(super) fn select_update(&mut self, row: i32, col: u16, right_half: bool) {
        let max_row = i32::try_from(self.term.screen_lines()).unwrap_or(i32::MAX) - 1;
        let row = row.clamp(0, max_row);
        let point = self.point_at(u16::try_from(row).unwrap_or(0), col);
        if let Some(selection) = self.term.selection.as_mut() {
            selection.update(point, side(right_half));
        }
    }

    pub(super) fn select_all(&mut self) {
        let top = Point::new(self.term.topmost_line(), Column(0));
        let bottom = Point::new(self.term.bottommost_line(), self.term.last_column());
        let mut selection = Selection::new(SelectionType::Simple, top, Side::Left);
        selection.update(bottom, Side::Right);
        self.term.selection = Some(selection);
    }

    /// The selection as text (`None` when nothing, or only blank cells, is selected).
    pub(super) fn selected_text(&self) -> Option<String> {
        self.term
            .selection_to_string()
            .filter(|text| !text.is_empty())
    }

    fn selection_range(&self) -> Option<SelectionRange> {
        self.term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(&self.term))
    }

    /// Text of grid line `line` (negative = history), trailing blanks dropped.
    pub(super) fn line_text(&self, line: Line) -> String {
        let row = &self.term.grid()[line];
        let mut text = String::new();
        for col in 0..self.term.columns() {
            let cell = &row[Column(col)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            text.push(cell.c);
            for mark in cell.zerowidth().into_iter().flatten() {
                text.push(*mark);
            }
        }
        text.truncate(text.trim_end().len());
        text
    }

    /// The live screen as text rows, whatever part of the history is being viewed.
    pub(super) fn live_lines(&self) -> Vec<String> {
        (0..self.term.screen_lines())
            .map(|row| self.line_text(Line(i32::try_from(row).unwrap_or(i32::MAX))))
            .collect()
    }

    /// History plus live screen as text, without trailing blank rows; at most `max_lines` rows
    /// (the newest).
    pub(super) fn transcript(&self, max_lines: usize) -> Vec<String> {
        let top = self.term.topmost_line().0;
        let bottom = self.term.bottommost_line().0;
        let mut lines: Vec<String> = (top..=bottom)
            .map(|line| self.line_text(Line(line)))
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let skip = lines.len().saturating_sub(max_lines);
        lines.drain(..skip);
        lines
    }

    /// The viewed screen. Rows untouched since the previous call come from the cache; rows the
    /// selection, a search hit or the hovered link cross are copied and marked.
    pub(super) fn snapshot(&mut self, overlay: &Overlay<'_>) -> Snapshot {
        let rows = self.rows();
        let cols = self.cols();
        let offset = self.offset();
        let history = self.history();
        let top = -i32::try_from(offset).unwrap_or(i32::MAX);
        if self.cache.len() != usize::from(rows) {
            self.cache = (0..rows).map(|_| None).collect();
        }
        let mut cells: Vec<Arc<[TerminalCell]>> = Vec::with_capacity(usize::from(rows));
        for row in 0..rows {
            let index = usize::from(row);
            // Scrolled back, damage tracking does not cover the rows: any change rebuilds them.
            let stamp = if offset == 0 {
                self.stamps[index].max(self.all_changed)
            } else {
                self.clock
            };
            let fresh = self.cache[index]
                .as_ref()
                .filter(|cached| cached.stamp == stamp && cached.offset == offset);
            if let Some(cached) = fresh {
                cells.push(Arc::clone(&cached.cells));
                continue;
            }
            let line = &self.term.grid()[Line(top + i32::from(row))];
            let built: Arc<[TerminalCell]> = (0..cols)
                .map(|col| terminal_cell_from(&line[Column(usize::from(col))], self.term.colors()))
                .collect();
            self.cache[index] = Some(CachedRow {
                stamp,
                offset,
                cells: Arc::clone(&built),
            });
            cells.push(built);
        }
        self.mark_selection(&mut cells, top);
        mark_matches(&mut cells, overlay, history, offset);
        if let Some(link) = overlay.hover {
            for span in &link.spans {
                edit_span(&mut cells, span.row, span.start_col, span.end_col, |cell| {
                    cell.link_hover = true;
                });
            }
        }
        Snapshot {
            rows,
            cols,
            cells,
            cursor: self.cursor_view(),
            offset,
            history,
            modes: self.modes(),
        }
    }

    /// Mark the selected cells of the viewed rows (`top` is the grid line of viewed row 0).
    fn mark_selection(&self, cells: &mut [Arc<[TerminalCell]>], top: i32) {
        let Some(range) = self.selection_range() else {
            return;
        };
        for (row, line) in cells.iter_mut().enumerate() {
            let grid_line = top + i32::try_from(row).unwrap_or(i32::MAX);
            if grid_line < range.start.line.0 || grid_line > range.end.line.0 {
                continue;
            }
            let mut owned = line.to_vec();
            for (col, cell) in owned.iter_mut().enumerate() {
                let point = Point::new(Line(grid_line), Column(col));
                cell.selected = range.contains(point);
            }
            *line = owned.into();
        }
    }

    fn cursor_view(&self) -> Option<CursorView> {
        if self.offset() != 0 || !self.term.mode().contains(TermMode::SHOW_CURSOR) {
            return None;
        }
        let point = self.term.grid().cursor.point;
        let mut col = point.column.0;
        // The cursor sits on the first half of a wide character.
        if self.term.grid()[point]
            .flags
            .contains(Flags::WIDE_CHAR_SPACER)
        {
            col = col.saturating_sub(1);
        }
        let shape = match self.term.cursor_style().shape {
            VteCursorShape::Hidden => return None,
            VteCursorShape::Block => CursorShape::Block,
            VteCursorShape::Underline => CursorShape::Underline,
            VteCursorShape::Beam => CursorShape::Beam,
            VteCursorShape::HollowBlock => CursorShape::HollowBlock,
        };
        Some(CursorView {
            row: u16::try_from(point.line.0).ok()?,
            col: u16::try_from(col).ok()?,
            shape,
        })
    }
}

/// Copy row `row` of the snapshot (it may be shared with the cache) and let `edit` change the
/// cells in `start_col..end_col`.
fn edit_span(
    cells: &mut [Arc<[TerminalCell]>],
    row: u16,
    start_col: u16,
    end_col: u16,
    mut edit: impl FnMut(&mut TerminalCell),
) {
    let Some(line) = cells.get_mut(usize::from(row)) else {
        return;
    };
    let mut owned = line.to_vec();
    for cell in owned
        .iter_mut()
        .skip(usize::from(start_col))
        .take(usize::from(end_col.saturating_sub(start_col)))
    {
        edit(cell);
    }
    *line = owned.into();
}

fn side(right_half: bool) -> Side {
    if right_half { Side::Right } else { Side::Left }
}

/// Mark the cells of search hits that are on the viewed screen.
fn mark_matches(
    cells: &mut [Arc<[TerminalCell]>],
    overlay: &Overlay<'_>,
    history: usize,
    offset: usize,
) {
    // Document line (0 = oldest history row) of the first viewed row.
    let first = history.saturating_sub(offset);
    for (index, hit) in overlay.matches.iter().enumerate() {
        let mark = if overlay.current == Some(index) {
            Highlight::Current
        } else {
            Highlight::Found
        };
        for segment in hit.segments() {
            let Some(row) = segment
                .line
                .checked_sub(first)
                .and_then(|row| u16::try_from(row).ok())
                .filter(|row| usize::from(*row) < cells.len())
            else {
                continue;
            };
            edit_span(cells, row, segment.start_col, segment.end_col, |cell| {
                // The current hit wins where hits touch.
                if cell.highlight != Highlight::Current {
                    cell.highlight = mark;
                }
            });
        }
    }
}
