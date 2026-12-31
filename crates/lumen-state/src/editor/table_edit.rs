//! Editable CSV/TSV table cells: parse the open viewer text into full cells, apply edits and
//! write the rendered text back into the editor buffer (opening it on the first edit).

use lumen_editor::table_edit::{EditableTable, parse_editable};

use crate::State;
use crate::status::StatusMessage;

impl State {
    /// The open CSV/TSV file as full editable cells, when the table view is active.
    pub fn viewer_table_editable(&self) -> Option<EditableTable> {
        if !self.viewer_table_active() {
            return None;
        }
        let viewer = self.preview.viewer.as_ref()?;
        let format = self.viewer_table_format()?;
        parse_editable(format, &viewer.lines.join("\n")).ok()
    }

    /// Replace the open table with `table`, loading the editor on the first change so the
    /// result is saved like any other edit.
    pub(super) fn apply_editable_table(&mut self, table: &EditableTable) -> bool {
        let Some(viewer_path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        else {
            return false;
        };
        if table.truncated {
            self.status =
                StatusMessage::error(lumen_i18n::tr("editor_files.table.truncated_readonly"));
            return false;
        }
        let mut table = table.clone();
        if self.code.editor.is_none() {
            self.code.tools.table.internal = true;
            self.enter_edit_mode();
            self.code.tools.table.internal = false;
        }
        self.code.tools.table.keep = self.code.edit_mode;
        // The viewer's lines lose the final line break: the buffer knows whether there was one.
        if let Some(editor) = self
            .code
            .editor
            .as_ref()
            .filter(|editor| !editor.text.is_empty())
        {
            table.trailing_newline = editor.text.ends_with('\n');
        }
        let rendered = table.render();
        let same = self
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.path == viewer_path);
        if !same {
            self.status =
                StatusMessage::error(lumen_i18n::tr("state.msg.table_edit_needs_the_open_editor"));
            return false;
        }
        self.edit_buffer(|field| field.replace_all(&rendered));
        if let Some(viewer) = self.preview.viewer.as_mut() {
            viewer.lines = std::sync::Arc::new(rendered.lines().map(str::to_owned).collect());
            viewer.rev = viewer.rev.wrapping_add(1);
        }
        self.mark_dirty();
        true
    }
}
