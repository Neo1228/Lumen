//! Cell selection and in-place typing for the editable CSV/TSV table viewer, plus the row and
//! column actions of its toolbar. Cells are addressed as in the drawn grid: row 0 is the header.

use lumen_core::textfield::{Lines, TextField};
use lumen_input::KeyInput;

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;

/// The cell being typed into.
pub(crate) struct CellEdit {
    pub(crate) row: usize,
    pub(crate) column: usize,
    pub(crate) field: TextField,
}

/// What the view draws for the cell being edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditView {
    pub row: usize,
    pub column: usize,
    pub text: String,
    /// Caret as a character offset.
    pub caret: usize,
}

impl State {
    /// Whether the open table can be edited (CSV and TSV; JSON is read-only).
    pub fn table_cells_editable(&self) -> bool {
        self.viewer_table_editable().is_some()
    }

    /// The selected cell as (row, column) of the drawn grid.
    pub fn table_selection(&self) -> Option<(usize, usize)> {
        self.code.tools.table.selected
    }

    /// The cell being typed into.
    pub fn table_cell_edit(&self) -> Option<CellEditView> {
        let edit = self.code.tools.table.editing.as_ref()?;
        Some(CellEditView {
            row: edit.row,
            column: edit.column,
            text: edit.field.text().to_owned(),
            caret: edit.field.caret_index(),
        })
    }

    fn table_dims(&self) -> Option<(usize, usize)> {
        let table = self.viewer_table_editable()?;
        Some((table.rows.len() + 1, table.columns.len()))
    }

    /// Select a cell (committing a cell being typed into first).
    pub fn table_select(&mut self, row: usize, column: usize) {
        self.table_commit_edit();
        let Some((rows, columns)) = self.table_dims() else {
            return;
        };
        self.code.tools.table.selected = Some((
            row.min(rows.saturating_sub(1)),
            column.min(columns.saturating_sub(1)),
        ));
        self.set_focus(FocusArea::Viewer);
        self.mark_dirty();
    }

    /// Move the selection by whole cells, keeping it inside the grid.
    pub fn table_move_selection(&mut self, d_row: isize, d_col: isize) {
        let Some((rows, columns)) = self.table_dims() else {
            return;
        };
        self.table_commit_edit();
        let (row, column) = self.code.tools.table.selected.unwrap_or((0, 0));
        let row = row.saturating_add_signed(d_row).min(rows.saturating_sub(1));
        let column = column
            .saturating_add_signed(d_col)
            .min(columns.saturating_sub(1));
        self.code.tools.table.selected = Some((row, column));
        self.mark_dirty();
    }

    /// Start typing into the selected cell.
    pub fn table_begin_edit(&mut self) -> bool {
        let Some(table) = self.viewer_table_editable() else {
            return false;
        };
        let (row, column) = self.code.tools.table.selected.unwrap_or((0, 0));
        let text = if row == 0 {
            table.columns.get(column).cloned()
        } else {
            table.cell(row - 1, column).map(str::to_owned)
        };
        let Some(text) = text else {
            return false;
        };
        let mut field = TextField::with_text(Lines::Single, &text);
        field.move_line_end(false);
        self.code.tools.table.selected = Some((row, column));
        self.code.tools.table.editing = Some(CellEdit { row, column, field });
        self.set_focus(FocusArea::Viewer);
        self.mark_dirty();
        true
    }

    /// Write the cell being typed into back to the table (and the editor buffer).
    pub fn table_commit_edit(&mut self) -> bool {
        let Some(edit) = self.code.tools.table.editing.take() else {
            return false;
        };
        let value = edit.field.text().to_owned();
        let (row, column) = (edit.row, edit.column);
        let applied = if row == 0 {
            self.table_mutate(|table| {
                let cell = table.columns.get_mut(column).ok_or_else(|| {
                    crate::i18n::tr_with(
                        "korean.msg.column_is_out_of_range",
                        &[("column", &column)],
                    )
                })?;
                if *cell == value {
                    return Ok(false);
                }
                *cell = value;
                Ok(true)
            })
        } else {
            self.table_mutate(|table| {
                if table.cell(row - 1, column) == Some(value.as_str()) {
                    return Ok(false);
                }
                table.set_cell(row - 1, column, value)?;
                Ok(true)
            })
        };
        self.mark_dirty();
        applied
    }

    /// Drop the cell edit without writing it.
    pub fn table_cancel_edit(&mut self) {
        if self.code.tools.table.editing.take().is_some() {
            self.mark_dirty();
        }
    }

    fn table_mutate(
        &mut self,
        mutate: impl FnOnce(&mut lumen_editor::table_edit::EditableTable) -> Result<bool, String>,
    ) -> bool {
        let Some(mut table) = self.viewer_table_editable() else {
            return false;
        };
        match mutate(&mut table) {
            Ok(true) => self.apply_editable_table(&table),
            Ok(false) => false,
            Err(err) => {
                self.status = StatusMessage::error(err);
                false
            }
        }
    }

    /// Insert an empty row below the selection (at the end without one).
    pub fn table_add_row(&mut self) -> bool {
        self.table_commit_edit();
        let (row, column) = self.code.tools.table.selected.unwrap_or((usize::MAX, 0));
        let at = if row == usize::MAX { usize::MAX } else { row };
        let done = self.table_mutate(|table| {
            table.insert_row(at)?;
            Ok(true)
        });
        if done {
            let target = at.min(
                self.viewer_table_editable()
                    .map_or(0, |t| t.rows.len())
                    .saturating_sub(1),
            ) + 1;
            self.code.tools.table.selected = Some((target.max(1), column));
        }
        done
    }

    /// Insert an empty column after the selection (at the end without one).
    pub fn table_add_column(&mut self) -> bool {
        self.table_commit_edit();
        let columns = self.table_dims().map_or(0, |(_, c)| c);
        let at = self
            .code
            .tools
            .table
            .selected
            .map_or(columns, |(_, c)| c + 1);
        let name = format!("column{}", columns + 1);
        let done = self.table_mutate(|table| {
            table.insert_column(at, &name)?;
            Ok(true)
        });
        if done {
            let row = self.code.tools.table.selected.map_or(0, |(r, _)| r);
            self.code.tools.table.selected = Some((row, at));
        }
        done
    }

    /// Remove the selected data row.
    pub fn table_remove_row(&mut self) -> bool {
        self.table_commit_edit();
        let Some((row, column)) = self.code.tools.table.selected else {
            return false;
        };
        if row == 0 {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.table_header_row_stays"));
            return false;
        }
        let done = self.table_mutate(|table| {
            table.remove_row(row - 1)?;
            Ok(true)
        });
        if done {
            let rows = self.table_dims().map_or(1, |(r, _)| r);
            self.code.tools.table.selected = Some((row.min(rows.saturating_sub(1)), column));
        }
        done
    }

    /// Remove the selected column.
    pub fn table_remove_column(&mut self) -> bool {
        self.table_commit_edit();
        let Some((row, column)) = self.code.tools.table.selected else {
            return false;
        };
        let done = self.table_mutate(|table| {
            table.remove_column(column)?;
            Ok(true)
        });
        if done {
            let columns = self.table_dims().map_or(1, |(_, c)| c);
            self.code.tools.table.selected = Some((row, column.min(columns.saturating_sub(1))));
        }
        done
    }

    /// Save the table to its file.
    pub fn table_save(&mut self) -> bool {
        self.table_commit_edit();
        if !self.code.editor.as_ref().is_some_and(|editor| editor.dirty) {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.table_nothing_to_save"));
            return false;
        }
        self.save_editor(false);
        true
    }

    /// Keys of the table viewer: arrows move, Enter or typing edits, Tab walks the cells.
    pub(crate) fn table_key(&mut self, key: &KeyInput) -> bool {
        if self.focus() != FocusArea::Viewer || !self.table_cells_editable() {
            return false;
        }
        if self.code.tools.prompt.is_some() {
            return false;
        }
        if self.code.tools.table.editing.is_some() {
            return self.table_edit_key(key);
        }
        match key {
            KeyInput::Up => self.table_move_selection(-1, 0),
            KeyInput::Down => self.table_move_selection(1, 0),
            KeyInput::Left => self.table_move_selection(0, -1),
            KeyInput::Right | KeyInput::Tab => self.table_move_selection(0, 1),
            KeyInput::BackTab => self.table_move_selection(0, -1),
            KeyInput::Enter => {
                return self.table_begin_edit();
            }
            KeyInput::Delete | KeyInput::Backspace => {
                if self.code.tools.table.selected.is_none() {
                    return false;
                }
                self.code.tools.table.editing = None;
                self.table_begin_edit();
                if let Some(edit) = self.code.tools.table.editing.as_mut() {
                    edit.field.set_text("");
                }
                self.table_commit_edit();
            }
            KeyInput::Text(text)
                if !text.chars().any(char::is_control)
                    && self.code.tools.table.selected.is_some() =>
            {
                if !self.table_begin_edit() {
                    return false;
                }
                if let Some(edit) = self.code.tools.table.editing.as_mut() {
                    edit.field.set_text("");
                    edit.field.insert(text);
                }
                self.mark_dirty();
            }
            _ => return false,
        }
        true
    }

    fn table_edit_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Enter => {
                self.table_commit_edit();
                self.table_move_selection(1, 0);
            }
            KeyInput::Tab => {
                self.table_commit_edit();
                self.table_move_selection(0, 1);
            }
            KeyInput::BackTab => {
                self.table_commit_edit();
                self.table_move_selection(0, -1);
            }
            KeyInput::Escape => self.table_cancel_edit(),
            other => {
                let Some(edit) = self.code.tools.table.editing.as_mut() else {
                    return false;
                };
                let handled = crate::composer_field::field::edit_field_key(&mut edit.field, other);
                if !handled {
                    return false;
                }
                self.mark_dirty();
            }
        }
        true
    }
}
