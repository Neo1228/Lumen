//! Colours, render options, snapshots and prediction.

use super::*;

impl TerminalSession {
    /// Mark the terminal as running on a remote host (an `ssh` or `mosh` session). Only remote
    /// terminals predict typed text, see [`Self::set_prediction`].
    pub fn set_remote(&mut self, remote: bool) {
        self.predict.set_remote(remote);
    }

    /// Choose when typed text is drawn before the remote host echoes it, and how it is marked.
    pub fn set_prediction(&mut self, mode: PredictMode, style: PredictStyle) {
        self.predict.set_prediction(mode, style);
    }

    /// Cells of the real screen the predictor needs.
    pub(super) fn predict_probe(&self) -> predict::Probe {
        self.emu().predict_probe()
    }

    pub(super) fn emu(&self) -> impl std::ops::DerefMut<Target = Emulator> + '_ {
        self.shared.emu.lock()
    }

    /// Colours answered to OSC 10/11 queries; set it when the theme changes.
    pub fn set_default_colors(&self, colors: DefaultColors) {
        *lock(&self.shared.colors) = colors;
    }

    /// Change the history length kept above the screen.
    pub fn set_scrollback(&self, rows: usize) {
        self.emu().set_scrollback(rows);
        self.shared.changed();
    }

    /// Switch to a resolved colour scheme (a named palette or an imported theme).
    pub fn set_colors(&self, colors: TerminalColors) {
        if *lock(&self.shared.palette) == colors {
            return;
        }
        *lock(&self.shared.palette) = colors;
        self.emu().set_colors(colors);
        self.shared.changed();
    }

    /// Set the bold-bright and minimum-contrast colouring (idempotent).
    pub fn set_render_options(&self, options: RenderOptions) {
        if self.emu().set_render_options(options) {
            self.shared.changed();
        }
    }

    /// The colour scheme the terminal currently uses.
    pub fn colors(&self) -> TerminalColors {
        *lock(&self.shared.palette)
    }

    /// The viewed screen with the selection, `overlay` (search hits, hovered link) and cursor.
    /// Rows nothing changed in share their allocation with the previous snapshot.
    pub fn snapshot(&self, overlay: &Overlay<'_>) -> Snapshot {
        let mut snapshot = self.emu().snapshot(overlay);
        if snapshot.offset == 0 {
            self.draw_predictions(&mut snapshot);
        }
        snapshot
    }

    /// Draw the unconfirmed typed text onto `snapshot` (rows are copied, never shared with the
    /// cached screen).
    pub(super) fn draw_predictions(&self, snapshot: &mut Snapshot) {
        let cells = self.predict.visible(Instant::now());
        if cells.is_empty() {
            return;
        }
        let style = self.predict.style();
        for predicted in &cells {
            let Some(shared) = snapshot.cells.get_mut(usize::from(predicted.row)) else {
                continue;
            };
            let mut row = shared.to_vec();
            predict::mark_row(&mut row, *predicted, style);
            *shared = Arc::from(row);
        }
        if let (Some((row, col)), Some(cursor)) =
            (self.predict.visible_cursor(), snapshot.cursor.as_mut())
            && cursor.row == row
        {
            cursor.col = col;
        }
    }

    /// The viewed screen as cells, without overlays.
    #[cfg(test)]
    pub fn screen_cells(&self) -> Vec<Vec<TerminalCell>> {
        self.snapshot(&Overlay::default())
            .cells
            .iter()
            .map(|row| row.to_vec())
            .collect()
    }

    /// Cursor (`row`, `col`) on the live screen.
    pub fn cursor(&self) -> (u16, u16) {
        let emu = self.emu();
        let point = emu.term.grid().cursor.point;
        (
            u16::try_from(point.line.0).unwrap_or(0),
            u16::try_from(point.column.0).unwrap_or(0),
        )
    }

    pub fn cursor_visible(&self) -> bool {
        self.snapshot(&Overlay::default()).cursor.is_some()
    }
}
