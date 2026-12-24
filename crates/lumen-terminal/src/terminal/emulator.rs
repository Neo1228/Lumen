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

use super::cells::{Highlight, RenderOptions, TerminalCell, terminal_cell_from};
use super::images::{ImageScanner, InlineImage, MAX_RETAINED_BYTES};
use super::input::InputModes;
use super::marks::{MarkKind, Osc133Scanner, ShellCommand, ShellEvent};
use super::palette::TerminalColors;
use super::program_status::{Osc7501Scanner, PROGRAM_STATUS_QUERY_REPLY, ProgramStatusEvent};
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

fn config_for(cols: u16, scrollback: Option<usize>) -> Config {
    Config {
        scrolling_history: scrollback.map_or_else(
            || history_lines_for(cols),
            |rows| rows.min(MAX_HISTORY_LINES),
        ),
        // A program may put text on the clipboard (tmux, vim over ssh); it may never read it.
        osc52: Osc52::OnlyCopy,
        // Advertise and honour the Kitty keyboard protocol (CSI > flags u push/pop).
        kitty_keyboard: true,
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
    /// Exit status badges for finished commands visible on the viewed screen.
    pub exit_badges: Vec<ExitBadge>,
    /// Inline images (iTerm2 OSC 1337 / Kitty graphics) visible on the viewed screen.
    pub inline_images: Vec<PlacedImage>,
}

/// An inline image anchored at a grid cell (0-based viewed row and column).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedImage {
    pub row: u16,
    pub col: u16,
    pub image: InlineImage,
}

/// A command's exit status pinned to a viewed row, drawn at the right edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitBadge {
    pub row: u16,
    pub exit: i32,
    pub failed: bool,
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
    /// Resolved colour scheme for ANSI slots.
    palette: TerminalColors,
    /// Bold-bright and minimum-contrast colouring.
    render: RenderOptions,
    /// Preferred history length in rows (`None`: fit [`SCROLLBACK_BYTES`] at the width).
    scrollback: Option<usize>,
    /// Parser for OSC 133 shell integration markers in the raw stream.
    osc133: Osc133Scanner,
    /// Parser for OSC 7501 program status reports and the stream events that end them.
    osc7501: Osc7501Scanner,
    /// Updates seen since the UI last took them.
    program_status: Vec<ProgramStatusEvent>,
    /// Sender of emulator events, used to answer the OSC 7501 probe.
    event_tx: Sender<Event>,
    /// Prompt start lines (absolute grid coordinates).
    prompt_marks: Vec<i32>,
    /// Commands tracked from prompt to finish.
    commands: Vec<ShellCommand>,
    /// Command whose `C` arrived but not yet `D`.
    pending_command: Option<ShellCommand>,
    /// Streaming inline-image protocol parser.
    image_scanner: ImageScanner,
    /// Images placed on the screen, anchored by grid line (shifted with history/scrolling).
    inline_images: Vec<(i32, u16, InlineImage)>,
    /// Size of one cell in pixels, for reserving the rows a picture covers.
    cell_px: (f32, f32),
}

impl Emulator {
    #[cfg(test)]
    pub(super) fn new(rows: u16, cols: u16) -> Self {
        Self::new_with_scrollback(rows, cols, None)
    }

    /// Screen model with a preferred history length in rows.
    pub(super) fn new_with_scrollback(rows: u16, cols: u16, scrollback: Option<usize>) -> Self {
        let (tx, events) = mpsc::channel();
        let event_tx = tx.clone();
        let size = GridSize {
            rows: usize::from(rows),
            cols: usize::from(cols),
        };
        Self {
            term: Term::new(config_for(cols, scrollback), &size, Listener(tx)),
            processor: Processor::new(),
            events,
            clock: 1,
            stamps: vec![0; usize::from(rows)],
            all_changed: 1,
            cache: Vec::new(),
            palette: TerminalColors::default(),
            render: RenderOptions::default(),
            scrollback,
            osc133: Osc133Scanner::new(),
            osc7501: Osc7501Scanner::new(),
            program_status: Vec::new(),
            event_tx,
            prompt_marks: Vec::new(),
            commands: Vec::new(),
            pending_command: None,
            image_scanner: ImageScanner::new(),
            inline_images: Vec::new(),
            cell_px: (8.0, 19.0),
        }
    }

    /// Change the preferred history length in rows.
    pub(super) fn set_scrollback(&mut self, rows: usize) {
        self.scrollback = Some(rows);
        let cols = self.cols();
        self.term.set_options(config_for(cols, self.scrollback));
        self.absorb_damage();
        self.cache.clear();
        self.all_changed = self.clock;
    }

    /// Change how cells are coloured beyond the palette; rows are rebuilt when it differs.
    pub(super) fn set_render_options(&mut self, render: RenderOptions) -> bool {
        if self.render == render {
            return false;
        }
        self.render = render;
        self.cache.clear();
        self.clock += 1;
        self.all_changed = self.clock;
        true
    }

    /// Change to a resolved colour scheme (named or imported).
    pub(super) fn set_colors(&mut self, palette: TerminalColors) {
        self.palette = palette;
        self.cache.clear();
        self.clock += 1;
        self.all_changed = self.clock;
    }

    /// Parse `bytes` into the screen and record OSC 133 shell marks at the exact cursor
    /// position the sequence appears at.
    pub(super) fn feed(&mut self, bytes: &[u8]) {
        for event in self.osc7501.feed(bytes) {
            if event == ProgramStatusEvent::Query {
                let _ = self
                    .event_tx
                    .send(Event::PtyWrite(PROGRAM_STATUS_QUERY_REPLY.to_owned()));
            } else {
                self.program_status.push(event);
            }
        }
        let events = self.osc133.feed(bytes);
        if events.is_empty() {
            self.feed_raw(bytes);
            return;
        }
        let mut start = 0usize;
        for (offset, event) in events {
            let upto = offset.min(bytes.len()).max(start);
            if upto > start {
                self.feed_raw(&bytes[start..upto]);
                start = upto;
            }
            self.record_event(event);
        }
        if start < bytes.len() {
            self.feed_raw(&bytes[start..]);
        }
    }

    fn feed_raw(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let pending_before = self.image_scanner.pending_len();
        let inline = self.image_scanner.feed(bytes);
        if inline.is_empty() {
            self.advance_segment(bytes);
            return;
        }
        let mut done = 0usize;
        for (end_pos, image) in inline {
            let at = end_pos
                .saturating_sub(pending_before)
                .min(bytes.len())
                .max(done);
            if at > done {
                self.advance_segment(&bytes[done..at]);
                done = at;
            }
            let anchor_line = self.term.grid().cursor.point.line.0;
            let anchor_col = self
                .term
                .grid()
                .cursor
                .point
                .column
                .0
                .min(u16::MAX as usize) as u16;
            let mut held: usize = self
                .inline_images
                .iter()
                .map(|(_, _, image)| image.data.len())
                .sum();
            held += image.data.len();
            while !self.inline_images.is_empty()
                && (self.inline_images.len() >= 128 || held > MAX_RETAINED_BYTES)
            {
                held -= self.inline_images.remove(0).2.data.len();
            }
            let (_, rows) = image.cell_span(self.cell_px.0, self.cell_px.1);
            self.inline_images.push((anchor_line, anchor_col, image));
            // Like a terminal that draws pictures: the text carries on below the picture.
            let screen_rows = u16::try_from(self.term.screen_lines()).unwrap_or(u16::MAX);
            let down = rows.min(screen_rows.saturating_sub(1)).max(1);
            let mut advance = b"\r".to_vec();
            advance.extend(std::iter::repeat_n(b'\n', usize::from(down)));
            self.advance_segment(&advance);
        }
        if done < bytes.len() {
            self.advance_segment(&bytes[done..]);
        }
    }

    fn advance_segment(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let old_history = self.term.history_size();
        // alacritty_terminal 0.26 `clear_screen(All)` on an empty viewport with no history
        // scans to line 0 instead of finding nothing and pushes one blank line into the
        // scrollback. ED2 on a blank screen is a no-op, so drop that phantom line.
        let blank_clear = self.term.history_size() == 0 && self.viewport_is_empty();
        self.processor.advance(&mut self.term, bytes);
        if blank_clear && self.term.history_size() == 1 && self.line_is_empty(Line(-1)) {
            self.term.grid_mut().clear_history();
        }
        self.absorb_damage();
        let new_history = self.term.history_size();
        if new_history > old_history {
            let shift = i32::try_from(new_history - old_history).unwrap_or(i32::MAX);
            self.shift_marks(-shift);
            for (line, _, _) in &mut self.inline_images {
                *line = line.saturating_sub(shift);
            }
        } else if new_history < old_history {
            // The history was erased (ED3): old coordinates no longer name its lines.
            self.prompt_marks.clear();
            self.commands.clear();
            self.pending_command = None;
            self.inline_images.clear();
        }
        self.prune_marks();
    }

    fn cursor_line(&self) -> i32 {
        self.term.grid().cursor.point.line.0
    }

    fn shift_line(line: &mut i32, delta: i32) {
        *line = line.saturating_add(delta);
    }

    fn shift_marks(&mut self, delta: i32) {
        for line in &mut self.prompt_marks {
            Self::shift_line(line, delta);
        }
        for command in &mut self.commands {
            Self::shift_line(&mut command.prompt_line, delta);
            Self::shift_line(&mut command.input_line, delta);
            Self::shift_line(&mut command.output_line, delta);
            if let Some(line) = &mut command.end_line {
                Self::shift_line(line, delta);
            }
        }
        if let Some(command) = &mut self.pending_command {
            Self::shift_line(&mut command.prompt_line, delta);
            Self::shift_line(&mut command.input_line, delta);
            Self::shift_line(&mut command.output_line, delta);
        }
    }

    fn prune_marks(&mut self) {
        let top = self.term.topmost_line().0;
        let bottom = self.term.bottommost_line().0;
        self.prompt_marks
            .retain(|line| *line >= top && *line <= bottom + 1);
        self.commands.retain(|command| {
            let anchor = command.end_line.unwrap_or(command.output_line);
            anchor >= top
        });
        if self
            .pending_command
            .is_some_and(|command| command.output_line < top)
        {
            self.pending_command = None;
        }
        if self.commands.len() > 1000 {
            let drop = self.commands.len() - 1000;
            self.commands.drain(..drop);
        }
    }

    fn record_event(&mut self, event: ShellEvent) {
        if self.modes().alt_screen {
            return;
        }
        let line = self.cursor_line();
        let col = u16::try_from(self.term.grid().cursor.point.column.0).unwrap_or(u16::MAX);
        match event.kind {
            MarkKind::PromptStart => {
                if self.prompt_marks.last() != Some(&line) {
                    self.prompt_marks.push(line);
                }
                self.pending_command = Some(ShellCommand {
                    prompt_line: line,
                    input_line: line,
                    input_col: col,
                    output_line: line,
                    output_col: col,
                    end_line: None,
                    exit: None,
                });
            }
            MarkKind::PromptEnd => {
                if let Some(command) = &mut self.pending_command {
                    command.input_line = line;
                    command.input_col = col;
                }
            }
            MarkKind::CommandStart => {
                let command = self.pending_command.get_or_insert(ShellCommand {
                    prompt_line: line,
                    input_line: line,
                    input_col: col,
                    output_line: line,
                    output_col: col,
                    end_line: None,
                    exit: None,
                });
                command.output_line = line;
                command.output_col = col;
            }
            MarkKind::CommandFinished => {
                let Some(mut command) = self.pending_command.take() else {
                    return;
                };
                command.end_line = Some(line);
                command.exit = event.exit.or(Some(0));
                self.commands.push(command);
            }
        }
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

    /// Program status updates (OSC 7501) seen since the last call.
    pub(super) fn take_program_status(&mut self) -> Vec<ProgramStatusEvent> {
        std::mem::take(&mut self.program_status)
    }

    /// Events raised since the last call (replies, title, clipboard, bell).
    pub(super) fn take_events(&mut self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// Tell the screen how big a cell is in pixels, so a picture reserves the right rows.
    pub(super) fn set_cell_pixels(&mut self, width: f32, height: f32) {
        if width >= 1.0 && height >= 1.0 {
            self.cell_px = (width, height);
        }
    }

    pub(super) fn resize(&mut self, rows: u16, cols: u16) {
        self.prompt_marks.clear();
        self.commands.clear();
        self.pending_command = None;
        let size = GridSize {
            rows: usize::from(rows),
            cols: usize::from(cols),
        };
        self.term.resize(size);
        self.term.set_options(config_for(cols, self.scrollback));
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

    /// Cursor, width, screen kind and the characters of the cursor's row, for predictive echo.
    pub(super) fn predict_probe(&self) -> super::predict::Probe {
        let grid = self.term.grid();
        let point = grid.cursor.point;
        let columns = self.term.columns();
        let row = (0..columns)
            .map(|col| grid[point.line][Column(col)].c)
            .collect();
        super::predict::Probe {
            cursor: (
                u16::try_from(point.line.0).unwrap_or(0),
                u16::try_from(point.column.0).unwrap_or(0),
            ),
            cols: u16::try_from(columns).unwrap_or(0),
            alt_screen: self.term.mode().contains(TermMode::ALT_SCREEN),
            row,
        }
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

    /// Prompt start lines, oldest first (absolute grid coordinates).
    pub(super) fn prompt_lines(&self) -> Vec<i32> {
        self.prompt_marks.clone()
    }

    /// Commands tracked from the markers, oldest first.
    pub(super) fn commands(&self) -> &[ShellCommand] {
        &self.commands
    }

    /// Text of grid line `line` between columns `start_col` and `end_col` (exclusive).
    fn line_text_cols(&self, line: Line, start_col: usize, end_col: usize) -> String {
        let row = &self.term.grid()[line];
        let cols = self.term.columns();
        let mut text = String::new();
        for col in start_col.min(cols)..end_col.min(cols) {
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
        text.trim_end().to_owned()
    }

    /// The command line(s) between the `B` mark and the `C` mark of a finished command.
    fn command_text(&self, command: &ShellCommand) -> Option<String> {
        let start_line = command.input_line.min(command.output_line);
        let end_line = command.input_line.max(command.output_line);
        let cols = self.term.columns();
        let mut lines = Vec::new();
        for line in start_line..=end_line {
            let from = if line == command.input_line {
                usize::from(command.input_col)
            } else {
                0
            };
            let to = if line == command.output_line {
                usize::from(command.output_col)
            } else {
                cols
            };
            let text = if line == start_line && line == end_line && to < from {
                self.line_text_cols(Line(line), from, cols)
            } else {
                self.line_text_cols(Line(line), from, to)
            };
            lines.push(text);
        }
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        while lines.first().is_some_and(String::is_empty) {
            lines.remove(0);
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n").trim().to_owned()).filter(|text| !text.is_empty())
        }
    }

    /// Command lines finished in this session (from OSC 133 marks), oldest first.
    pub(super) fn command_history(&self) -> Vec<String> {
        self.commands
            .iter()
            .filter_map(|command| self.command_text(command))
            .collect()
    }

    /// Scroll so `line` sits at the top of the view (clamped to the history).
    pub(super) fn reveal_line_at_top(&mut self, line: i32) {
        let history = i32::try_from(self.history()).unwrap_or(i32::MAX);
        let target = (-line).clamp(0, history);
        let delta = target - i32::try_from(self.offset()).unwrap_or(0);
        if delta != 0 {
            self.scroll(Scroll::Delta(delta));
        }
    }

    /// Scroll to the previous (`older`) or next prompt mark relative to the view. True when the
    /// view moved.
    pub(super) fn jump_prompt(&mut self, older: bool) -> bool {
        if self.prompt_marks.is_empty() {
            return false;
        }
        let offset = i32::try_from(self.offset()).unwrap_or(0);
        let reference = -offset;
        let target = if older {
            self.prompt_marks
                .iter()
                .copied()
                .filter(|line| *line < reference)
                .max()
        } else {
            self.prompt_marks
                .iter()
                .copied()
                .filter(|line| *line > reference)
                .min()
        };
        match target {
            Some(line) => {
                let before = self.offset();
                self.reveal_line_at_top(line);
                self.offset() != before
            }
            None if !older => {
                let before = self.offset();
                self.scroll(Scroll::Bottom);
                self.offset() != before
            }
            None => false,
        }
    }

    /// The complete output of the newest finished command (from the `C` marker to the `D`
    /// marker), trailing blank rows dropped.
    pub(super) fn last_command_output(&self) -> Option<String> {
        let command = self.commands.last()?;
        let start = command.output_line;
        let end = command.end_line?;
        if end < start {
            return Some(String::new());
        }
        let mut lines: Vec<String> = (start..=end)
            .map(|line| self.line_text(Line(line)))
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        Some(lines.join("\n"))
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
                .map(|col| {
                    terminal_cell_from(
                        &line[Column(usize::from(col))],
                        self.term.colors(),
                        self.palette,
                        self.render,
                    )
                })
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
        let exit_badges = self
            .commands
            .iter()
            .filter_map(|command| {
                let exit = command.exit?;
                let end = command.end_line.unwrap_or(command.output_line);
                let row = end.checked_add(i32::try_from(offset).unwrap_or(0))?;
                if row < 0 || row >= i32::from(rows) {
                    return None;
                }
                Some(ExitBadge {
                    row: u16::try_from(row).ok()?,
                    exit,
                    failed: exit != 0,
                })
            })
            .collect();
        let inline_images = self
            .inline_images
            .iter()
            .filter_map(|(line, col, image)| {
                let row = line.checked_add(i32::try_from(offset).unwrap_or(0))?;
                if row < 0 || row >= i32::from(rows) {
                    return None;
                }
                Some(PlacedImage {
                    row: u16::try_from(row).ok()?,
                    col: *col,
                    image: image.clone(),
                })
            })
            .collect();
        Snapshot {
            rows,
            cols,
            cells,
            cursor: self.cursor_view(),
            offset,
            history,
            modes: self.modes(),
            exit_badges,
            inline_images,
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
