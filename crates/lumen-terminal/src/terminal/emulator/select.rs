//! Mouse selection on the grid.

use super::*;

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

impl Emulator {
    /// Grid point of cell (`row`, `col`) of the viewed screen.
    pub(crate) fn point_at(&self, row: u16, col: u16) -> Point {
        let line = i32::from(row) - i32::try_from(self.offset()).unwrap_or(i32::MAX);
        let col = usize::from(col).min(self.term.columns().saturating_sub(1));
        Point::new(Line(line), Column(col))
    }

    pub(crate) fn select_start(&mut self, row: u16, col: u16, right_half: bool, kind: SelectKind) {
        let point = self.point_at(row, col);
        self.term.selection = Some(Selection::new(kind.into(), point, side(right_half)));
    }

    pub(crate) fn select_update(&mut self, row: i32, col: u16, right_half: bool) {
        let max_row = i32::try_from(self.term.screen_lines()).unwrap_or(i32::MAX) - 1;
        let row = row.clamp(0, max_row);
        let point = self.point_at(u16::try_from(row).unwrap_or(0), col);
        if let Some(selection) = self.term.selection.as_mut() {
            selection.update(point, side(right_half));
        }
    }

    pub(crate) fn select_all(&mut self) {
        let top = Point::new(self.term.topmost_line(), Column(0));
        let bottom = Point::new(self.term.bottommost_line(), self.term.last_column());
        let mut selection = Selection::new(SelectionType::Simple, top, Side::Left);
        selection.update(bottom, Side::Right);
        self.term.selection = Some(selection);
    }

    /// The selection as text (`None` when nothing, or only blank cells, is selected).
    pub(crate) fn selected_text(&self) -> Option<String> {
        self.term
            .selection_to_string()
            .filter(|text| !text.is_empty())
    }

    pub(super) fn selection_range(&self) -> Option<SelectionRange> {
        self.term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(&self.term))
    }

    /// Mark the selected cells of the viewed rows (`top` is the grid line of viewed row 0).
    pub(super) fn mark_selection(&self, cells: &mut [Arc<[TerminalCell]>], top: i32) {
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
}

/// Copy row `row` of the snapshot (it may be shared with the cache) and let `edit` change the
/// cells in `start_col..end_col`.
pub(super) fn edit_span(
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

pub(super) fn side(right_half: bool) -> Side {
    if right_half { Side::Right } else { Side::Left }
}
