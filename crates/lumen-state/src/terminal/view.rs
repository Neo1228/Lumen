//! What the view reads and reports back for the terminal: the geometry of the drawn grid and
//! the frame model (snapshot, exit banner, search bar, scroll position).

use std::cell::Cell;

use lumen_terminal::terminal::{Overlay, Snapshot};

use super::TerminalState;
use crate::State;

/// An axis-aligned rectangle in window coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GridRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl GridRect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Where the view drew the terminal grid this frame; pointer input is mapped to cells through
/// it, and the PTY is sized from `rows` x `cols`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TerminalGrid {
    /// Top-left of cell (0, 0).
    pub x: f32,
    pub y: f32,
    pub cell_w: f32,
    pub row_h: f32,
    pub rows: u16,
    pub cols: u16,
    /// The scrollbar track, when one is drawn.
    pub track: Option<GridRect>,
}

impl TerminalGrid {
    pub(super) fn area(&self) -> GridRect {
        GridRect {
            x: self.x,
            y: self.y,
            w: self.cell_w * f32::from(self.cols),
            h: self.row_h * f32::from(self.rows),
        }
    }
}

/// The search bar as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchBarView {
    pub query: String,
    /// Caret position in chars.
    pub caret: usize,
    /// The query field has the keyboard (otherwise `n`/`N` step through hits).
    pub focused: bool,
    /// The `Aa` toggle is on: hits must match case.
    pub case_sensitive: bool,
    /// The `.*` toggle is on: the query is a regular expression.
    pub regex: bool,
    /// The **All tabs** toggle is on: hits span every terminal tab in the pane.
    pub all_tabs: bool,
    /// `3/12`, `No results`, `12+` (no current match yet) or `0/0` while the query is empty.
    pub summary: String,
}

/// The command history picker as drawn over the terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryPickerView {
    pub query: String,
    /// Caret position in chars.
    pub caret: usize,
    /// Selected row in `rows`.
    pub selected: usize,
    /// Visible rows, newest first, filtered by `query`.
    pub rows: Vec<String>,
    /// Total number of commands matching the query.
    pub total: usize,
}

/// The inline title rename field as drawn in the toolbar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameView {
    pub text: String,
    /// Caret position in chars.
    pub caret: usize,
}

/// The multi-line paste confirmation as drawn over the terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastePromptView {
    /// Number of lines in the pending paste.
    pub lines: usize,
    /// Start of the pasted text for the preview.
    pub preview: String,
    /// The preview was cut short.
    pub truncated: bool,
}

/// One frame of a live terminal.
#[derive(Clone, Debug)]
pub struct TerminalView {
    pub snapshot: Snapshot,
    /// How the shell ended (`exited with code 2`), once it has.
    pub exit: Option<String>,
    pub search: Option<SearchBarView>,
    /// The name the user gave the terminal, else the window title the program set (OSC 0/2).
    pub title: Option<String>,
    /// The shell's working directory (`~/work/app`), once known.
    pub cwd: Option<String>,
    /// IME composition to draw at the cursor (empty when none).
    pub preedit: String,
    /// Scrollbar thumb as fractions of the track: `(top, height)`; `None` without history.
    pub thumb: Option<(f32, f32)>,
    /// The terminal bell rang moments ago (visual flash).
    pub bell_flash: bool,
    /// Serial of the last bell, for the rim flash key.
    pub bell_serial: u64,
    /// Command history picker overlay, when open.
    pub history: Option<HistoryPickerView>,
    /// Inline title rename field, when open.
    pub rename: Option<RenameView>,
    /// The shell emitted OSC 133 prompt markers (prompt jumps and history are live).
    pub shell_integration: bool,
    /// Multi-line paste confirmation, when a paste waits.
    pub paste: Option<PastePromptView>,
    /// This pane is selected for broadcast input.
    pub broadcast: bool,
}

impl TerminalView {
    /// The view is scrolled into the history (the "jump to bottom" button shows).
    pub fn scrolled_back(&self) -> bool {
        self.snapshot.offset > 0
    }
}

/// Fractions `(top, height)` of the scrollbar thumb for a view `offset` rows back in `history`
/// rows above a screen of `rows`.
pub(super) fn thumb_fractions(offset: usize, history: usize, rows: u16) -> Option<(f32, f32)> {
    if history == 0 {
        return None;
    }
    let total = (history + usize::from(rows)) as f32;
    let height = (f32::from(rows) / total).clamp(0.04, 1.0);
    let top_row = (history - offset.min(history)) as f32;
    let top = (top_row / total).min(1.0 - height);
    Some((top, height))
}

impl State {
    /// The view reports where it drew the terminal grid (`None`: no terminal drawn this frame).
    pub fn report_terminal_grid(&self, grid: Option<TerminalGrid>) {
        self.terms.term.grid_report.set(grid);
    }

    /// The grid the view reported for the last frame.
    pub fn reported_terminal_grid(&self) -> Option<TerminalGrid> {
        self.terms.term.grid_report.get()
    }

    /// The live terminal for this frame, `None` without a session (a restored snapshot or the
    /// error is drawn from [`State::terminal_screen`]).
    pub fn terminal_view(&self) -> Option<TerminalView> {
        let session = self.terms.term.session.as_ref()?;
        let search = &self.terms.term.search;
        let overlay = Overlay {
            matches: &search.matches,
            current: search.current,
            hover: self.terms.term.hover.as_ref(),
        };
        let snapshot = session.snapshot(&overlay);
        let thumb = thumb_fractions(snapshot.offset, snapshot.history, snapshot.rows);
        Some(TerminalView {
            title: self
                .terms
                .term
                .title
                .clone()
                .or_else(|| self.shell_title(Some(session))),
            cwd: self.terminal_cwd_label(),
            preedit: self.terms.term.preedit.clone(),
            thumb,
            exit: session.exited.then(|| {
                session
                    .exit_info()
                    .map_or_else(|| "exited".into(), |info| info.describe())
            }),
            search: search.open.then(|| search.bar()),
            rename: self.terms.term.rename.view(),
            shell_integration: !session.commands().is_empty() || !session.prompt_lines().is_empty(),
            snapshot,
            bell_flash: self.terms.term.bell_flash.is_some(),
            bell_serial: self.terms.term.bell_serial,
            history: self.terminal_history_view(),
            paste: self.terminal_paste_view(),
            broadcast: self.terms.term.broadcast,
        })
    }
}

impl TerminalState {
    /// A fresh slot for the per-frame grid report.
    pub(super) fn new_grid_report() -> Cell<Option<TerminalGrid>> {
        Cell::new(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_tracks_the_view_position() {
        assert_eq!(thumb_fractions(0, 0, 24), None, "no history, no thumb");
        let (top, height) = thumb_fractions(0, 976, 24).unwrap_or_default();
        assert!((height - 0.024).abs() < 0.02 && top > 0.9, "{top} {height}");
        let (top, _) = thumb_fractions(976, 976, 24).unwrap_or_default();
        assert_eq!(top, 0.0, "scrolled to the oldest row: thumb at the top");
        let (_, height) = thumb_fractions(0, 100_000, 24).unwrap_or_default();
        assert!(height >= 0.04, "the thumb stays grabbable");
    }

    #[test]
    fn grid_area_and_hit_test() {
        let grid = TerminalGrid {
            x: 10.0,
            y: 20.0,
            cell_w: 8.0,
            row_h: 19.0,
            rows: 3,
            cols: 4,
            track: None,
        };
        let area = grid.area();
        assert_eq!((area.w, area.h), (32.0, 57.0));
        assert!(area.contains(10.0, 20.0) && !area.contains(42.0, 20.0));
    }
}
