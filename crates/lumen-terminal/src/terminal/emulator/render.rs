//! Render snapshots of the grid.

use super::*;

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

/// A snapshot row built from the grid alone, valid while `stamp` is unchanged.
pub(super) struct CachedRow {
    pub(super) stamp: u64,
    pub(super) offset: usize,
    pub(super) cells: Arc<[TerminalCell]>,
}

impl Emulator {
    /// Cursor, width, screen kind and the characters of the cursor's row, for predictive echo.
    pub(crate) fn predict_probe(&self) -> crate::terminal::predict::Probe {
        let grid = self.term.grid();
        let point = grid.cursor.point;
        let columns = self.term.columns();
        let row = (0..columns)
            .map(|col| grid[point.line][Column(col)].c)
            .collect();
        crate::terminal::predict::Probe {
            cursor: (
                u16::try_from(point.line.0).unwrap_or(0),
                u16::try_from(point.column.0).unwrap_or(0),
            ),
            cols: u16::try_from(columns).unwrap_or(0),
            alt_screen: self.term.mode().contains(TermMode::ALT_SCREEN),
            row,
        }
    }

    /// The viewed screen. Rows untouched since the previous call come from the cache; rows the
    /// selection, a search hit or the hovered link cross are copied and marked.
    pub(crate) fn snapshot(&mut self, overlay: &Overlay<'_>) -> Snapshot {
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

    pub(super) fn cursor_view(&self) -> Option<CursorView> {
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
