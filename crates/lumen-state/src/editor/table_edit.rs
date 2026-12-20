//! Editable CSV/TSV table cells: parse the open viewer text into full cells, apply edits and
//! write the rendered text back into the editor buffer (opening it on the first edit).

use lumen_editor::table::format_for_path;
use lumen_editor::table_edit::{EditableTable, parse_editable};

use crate::State;
use crate::status::StatusMessage;

impl State {
    /// The open CSV/TSV file as full editable cells, when the table view is active.
    pub fn viewer_table_editable(&self) -> Option<EditableTable> {
        if !self.viewer_table_active() {
            return None;
        }
        let viewer = self.viewer.as_ref()?;
        let format = format_for_path(&viewer.path)?;
        parse_editable(format, &viewer.lines.join("\n")).ok()
    }

    /// Replace the open table with `table`, loading the editor on the first change so the
    /// result is saved like any other edit.
    pub(super) fn apply_editable_table(&mut self, table: &EditableTable) -> bool {
        let Some(viewer_path) = self.viewer.as_ref().map(|viewer| viewer.path.clone()) else {
            return false;
        };
        if table.truncated {
            self.status =
                StatusMessage::error(crate::i18n::tr("editor_files.table.truncated_readonly"));
            return false;
        }
        let mut table = table.clone();
        if self.editor.is_none() {
            self.tools.table.internal = true;
            self.enter_edit_mode();
            self.tools.table.internal = false;
        }
        self.tools.table.keep = self.edit_mode;
        // The viewer's lines lose the final line break: the buffer knows whether there was one.
        if let Some(editor) = self
            .editor
            .as_ref()
            .filter(|editor| !editor.text.is_empty())
        {
            table.trailing_newline = editor.text.ends_with('\n');
        }
        let rendered = table.render();
        let same = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.path == viewer_path);
        if !same {
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.table_edit_needs_the_open_editor",
            ));
            return false;
        }
        self.edit_buffer(|field| field.replace_all(&rendered));
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.lines = rendered.lines().map(str::to_owned).collect();
            viewer.rev = viewer.rev.wrapping_add(1);
        }
        self.mark_dirty();
        true
    }

    fn mutate_editable_table(
        &mut self,
        mutate: impl FnOnce(&mut EditableTable) -> Result<(), String>,
    ) -> bool {
        let Some(mut table) = self.viewer_table_editable() else {
            return false;
        };
        // A capped table (or a partly loaded viewer) cannot be written back: the rows past the
        // cap would be dropped from the file on save.
        if table.truncated || self.viewer.as_ref().is_some_and(|viewer| viewer.truncated) {
            self.status =
                StatusMessage::error(crate::i18n::tr("editor_files.table.truncated_readonly"));
            return false;
        }
        if let Err(err) = mutate(&mut table) {
            self.status = StatusMessage::error(err);
            return false;
        }
        self.apply_editable_table(&table)
    }

    /// Text of one cell in the open table view.
    pub fn viewer_table_cell(&self, row: usize, column: usize) -> Option<String> {
        self.viewer_table_editable()?
            .cell(row, column)
            .map(str::to_owned)
    }

    /// Edit one cell of the open CSV/TSV table.
    pub fn viewer_table_set_cell(&mut self, row: usize, column: usize, value: &str) -> bool {
        self.mutate_editable_table(|table| table.set_cell(row, column, value))
    }

    /// Insert an empty row before `index` in the open CSV/TSV table.
    pub fn viewer_table_insert_row(&mut self, index: usize) -> bool {
        self.mutate_editable_table(|table| table.insert_row(index))
    }

    /// Remove row `index` from the open CSV/TSV table.
    pub fn viewer_table_remove_row(&mut self, index: usize) -> bool {
        self.mutate_editable_table(|table| table.remove_row(index))
    }

    /// Insert an empty column before `index` in the open CSV/TSV table.
    pub fn viewer_table_insert_column(&mut self, index: usize, name: &str) -> bool {
        let name = name.to_owned();
        self.mutate_editable_table(|table| table.insert_column(index, &name))
    }

    /// Remove column `index` from the open CSV/TSV table.
    pub fn viewer_table_remove_column(&mut self, index: usize) -> bool {
        self.mutate_editable_table(|table| table.remove_column(index))
    }

    /// Reorder columns in the open CSV/TSV table without changing row order.
    pub fn viewer_table_move_column(&mut self, from: usize, to: usize) -> bool {
        self.mutate_editable_table(|table| table.move_column(from, to))
    }
}
