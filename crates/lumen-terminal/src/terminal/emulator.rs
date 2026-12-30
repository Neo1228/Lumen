//! The screen model: an `alacritty_terminal` [`Term`] plus the escape-sequence parser that feeds
//! it, and the snapshot the UI draws.
//!
//! Nothing here touches a PTY or a thread, so the escape-sequence corpus tests drive it
//! directly. [`super::TerminalSession`] puts it behind a lock shared with the PTY reader.

mod history;
mod render;
mod select;
use self::history::mark_matches;
use self::render::CachedRow;
pub use self::render::{CursorShape, CursorView, ExitBadge, Overlay, PlacedImage, Snapshot};
pub use self::select::SelectKind;
use self::select::edit_span;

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
use lumen_core::program_status::ProgramStatusEvent;

use super::program_status::{Osc7501Scanner, PROGRAM_STATUS_QUERY_REPLY};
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
    /// The pending command's `C` has arrived: any later one is program output.
    pending_started: bool,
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
            pending_started: false,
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
            for (line, _) in &mut command.continuations {
                Self::shift_line(line, delta);
            }
            if let Some(line) = &mut command.end_line {
                Self::shift_line(line, delta);
            }
        }
        if let Some(command) = &mut self.pending_command {
            Self::shift_line(&mut command.prompt_line, delta);
            Self::shift_line(&mut command.input_line, delta);
            Self::shift_line(&mut command.output_line, delta);
            for (line, _) in &mut command.continuations {
                Self::shift_line(line, delta);
            }
        }
    }

    fn prune_marks(&mut self) {
        let top = self.term.topmost_line().0;
        let bottom = self.term.bottommost_line().0;
        self.prompt_marks
            .retain(|line| *line >= top && *line <= bottom + 1);
        self.commands.retain(|command| {
            // A command without output ends above where its output would have started.
            let anchor = command
                .end_line
                .map_or(command.output_line, |end| end.max(command.output_line));
            anchor >= top
        });
        if self
            .pending_command
            .as_ref()
            .is_some_and(|command| command.output_line < top)
        {
            self.pending_command = None;
        }
        if self.commands.len() > 1000 {
            let drop = self.commands.len() - 1000;
            self.commands.drain(..drop);
        }
    }

    /// A command whose prompt starts at `line`, `col`, before any later mark says more.
    fn command_at(line: i32, col: u16) -> ShellCommand {
        ShellCommand {
            prompt_line: line,
            input_line: line,
            input_col: col,
            output_line: line,
            output_col: col,
            ..ShellCommand::default()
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
                self.pending_command = Some(Self::command_at(line, col));
                self.pending_started = false;
            }
            MarkKind::PromptEnd => {
                if let Some(command) = &mut self.pending_command {
                    if event.continuation {
                        command.continuations.retain(|(held, _)| *held < line);
                        command.continuations.push((line, col));
                    } else {
                        command.input_line = line;
                        command.input_col = col;
                        command.continuations.clear();
                    }
                }
            }
            MarkKind::CommandStart => {
                let command = self
                    .pending_command
                    .get_or_insert_with(|| Self::command_at(line, col));
                command.output_line = line;
                command.output_col = col;
                if !std::mem::replace(&mut self.pending_started, true) {
                    command.command = event.command;
                }
            }
            MarkKind::CommandFinished => {
                let Some(mut command) = self.pending_command.take() else {
                    return;
                };
                // A mark at the start of a line ends the output on the line above, so the
                // next prompt is not part of it.
                command.end_line = Some(if col == 0 { line - 1 } else { line });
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
}
