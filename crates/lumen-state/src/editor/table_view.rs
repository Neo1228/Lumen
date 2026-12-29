//! Raw / table view toggle for JSON, CSV and TSV files in the viewer.

use std::cell::RefCell;

use lumen_editor::table::{Table, TableFormat, format_for_content, parse_table};

use crate::State;
use crate::status::StatusMessage;

type TableCache = (String, u64, Result<Table, String>);

/// Which buffer is shown as a table and the cached parse of its text.
#[derive(Default)]
pub(crate) struct TableUi {
    /// Path currently shown as a table (empty: raw view).
    path: String,
    /// Cached parse keyed by path, viewer revision and show flag.
    cache: RefCell<Option<TableCache>>,
    /// Cell edits keep the table on screen although they load the text editor.
    pub(crate) keep: bool,
    /// The editor is being entered by a cell edit, not by the user.
    pub(crate) internal: bool,
    /// Selected cell as (row, column) of the drawn grid: row 0 is the header.
    pub(crate) selected: Option<(usize, usize)>,
    /// The cell being typed into.
    pub(crate) editing: Option<super::table_ui::CellEdit>,
}

fn viewer_text(state: &State) -> String {
    state
        .preview
        .viewer
        .as_ref()
        .map(|viewer| viewer.lines.join("\n"))
        .unwrap_or_default()
}

impl crate::editor::EditorToolsState {
    /// Clear the table-view path (viewer closed).
    pub(crate) fn table_reset(&mut self) {
        self.table.path.clear();
        self.table.keep = false;
        self.table.selected = None;
        self.table.editing = None;
        *self.table.cache.borrow_mut() = None;
    }
}

impl State {
    /// Format the open file can be shown as a table in (`None` for other files).
    pub fn viewer_table_format(&self) -> Option<TableFormat> {
        let viewer = self.preview.viewer.as_ref()?;
        if viewer.is_binary {
            return None;
        }
        let head: String = viewer
            .lines
            .iter()
            .take(40)
            .fold(String::new(), |mut head, line| {
                head.push_str(line);
                head.push('\n');
                head
            });
        format_for_content(&viewer.path, &head)
    }

    /// Whether the open file has a table view (JSON, CSV or TSV).
    pub fn viewer_table_available(&self) -> bool {
        self.viewer_table_format().is_some()
    }

    /// Whether the open file is currently shown as a table instead of raw text.
    pub fn viewer_table_active(&self) -> bool {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return false;
        };
        if viewer.is_binary || (self.code.edit_mode && !self.code.tools.table.keep) {
            return false;
        }
        !self.code.tools.table.path.is_empty() && self.code.tools.table.path == viewer.path
    }

    /// Toggle raw / table view for the open JSON, CSV or TSV file.
    pub fn toggle_table_view(&mut self) {
        if self.preview.viewer.is_none() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.no_open_file"));
            return;
        }
        let Some(format) = self.viewer_table_format() else {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.table_view_is_available_for_json_csv_and_tsv_files",
            ));
            return;
        };
        let Some(viewer) = self
            .preview
            .viewer
            .as_ref()
            .filter(|viewer| !viewer.is_binary)
        else {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.table_view_is_available_for_json_csv_and_tsv_files",
            ));
            return;
        };
        let path = viewer.path.clone();
        if self.code.tools.table.path == path {
            self.code.tools.table.path.clear();
            self.code.tools.table.keep = false;
            self.code.tools.table.selected = None;
            self.code.tools.table.editing = None;
            self.preview.viewer_scroll = 0.0;
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.raw_view"));
        } else {
            // Parse up front so a malformed file keeps the raw view and says why.
            let text = viewer_text(self);
            match parse_table(format, &text) {
                Ok(table) => {
                    self.code.tools.table.path = path;
                    self.preview.viewer_scroll = 0.0;
                    self.preview.viewer_preview = false;
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.table_view_arg0_columns_arg1_rows",
                        &[
                            (
                                "arg0",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                    &(table.columns.len()),
                                )),
                            ),
                            (
                                "arg1",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                    &(table.rows.len()),
                                )),
                            ),
                        ],
                    ));
                }
                Err(err) => {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.table_view_unavailable_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ));
                }
            }
        }
        self.mark_dirty();
    }

    /// Parsed table of the open file for the view: columns, rows and truncation flag.
    pub fn viewer_table_data(&self) -> Option<Result<Table, String>> {
        if !self.viewer_table_active() {
            return None;
        }
        let viewer = self.preview.viewer.as_ref()?;
        let format = self.viewer_table_format()?;
        let key = (viewer.path.clone(), viewer.rev);
        if let Some((path, rev, table)) = self.code.tools.table.cache.borrow().as_ref()
            && *path == key.0
            && *rev == key.1
        {
            return Some(table.clone());
        }
        let text = viewer_text(self);
        let table = parse_table(format, &text);
        *self.code.tools.table.cache.borrow_mut() = Some((key.0, key.1, table.clone()));
        Some(table)
    }

    /// Invalidate the table-view path when the viewer closes or changes buffer.
    pub(crate) fn sync_table_view_path(&mut self) {
        let path = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.as_str());
        if self.code.tools.table.path.is_empty() {
            return;
        }
        if path != Some(self.code.tools.table.path.as_str()) {
            self.code.tools.table.path.clear();
            self.code.tools.table.keep = false;
            self.code.tools.table.selected = None;
            self.code.tools.table.editing = None;
        }
    }
}
