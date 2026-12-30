//! The Projects page over its own state: what needs nothing else of the app.

use super::model::ProjectCellEdit;
use super::*;
use lumen_integrations::forge::{ProjectField, ProjectFieldValue};

impl ForgeUi {
    pub(crate) fn close_projects_picker(&mut self) {
        self.tasks.projects.picker_open = false;
        self.tasks.projects.input_focus = ProjectInputFocus::None;
    }

    /// Put the keyboard in the picker search field.
    pub(crate) fn projects_focus_picker_search(&mut self) {
        self.tasks.projects.input_focus = ProjectInputFocus::PickerSearch;
        self.tasks.projects.edit = None;
    }

    /// Put the keyboard in the "add by URL or owner/number" field.
    pub(crate) fn projects_focus_paste(&mut self) {
        self.tasks.projects.input_focus = ProjectInputFocus::Paste;
        self.tasks.projects.edit = None;
        self.tasks.projects.paste_error = None;
    }

    /// Put the keyboard in the table's local filter field.
    pub(crate) fn projects_focus_filter(&mut self) {
        self.tasks.projects.input_focus = ProjectInputFocus::Filter;
        self.tasks.projects.edit = None;
    }

    /// Keep focus in the open cell editor after a click inside the input.
    pub(crate) fn projects_focus_cell(&mut self) {
        if self.tasks.projects.edit.is_some() {
            self.tasks.projects.input_focus = ProjectInputFocus::Cell;
        }
    }

    /// Empty the table's local filter.
    pub(crate) fn projects_clear_search(&mut self) {
        self.tasks.projects.search.clear();
    }

    /// Find a field of the active table's selected view.
    pub(super) fn project_field(&self, field_id: &str) -> Option<ProjectField> {
        self.tasks
            .projects
            .table
            .as_ref()?
            .view
            .fields
            .iter()
            .find(|field| field.id == field_id)
            .cloned()
    }

    /// Click an editable cell: open its option list or text/number/date draft.
    pub(crate) fn projects_begin_edit(&mut self, item_id: &str, field_id: &str) {
        self.tasks.projects.mutation_error = None;
        let Some(field) = self.project_field(field_id) else {
            return;
        };
        if !field.editable() {
            return;
        }
        let same = self
            .tasks
            .projects
            .edit
            .as_ref()
            .is_some_and(|edit| edit.item_id == item_id && edit.field_id == field_id);
        if same {
            self.projects_cancel_edit();
            return;
        }
        let current = self
            .tasks
            .projects
            .table
            .as_ref()
            .and_then(|table| table.rows.iter().find(|row| row.id == item_id))
            .and_then(|row| row.value(field_id))
            .cloned();
        let draft = match (field.data_type.as_str(), current) {
            ("TEXT", Some(ProjectFieldValue::Text(text))) => Some(text),
            ("NUMBER", Some(ProjectFieldValue::Number(number))) => Some(if number.fract() == 0.0 {
                format!("{}", number as i64)
            } else {
                format!("{number}")
            }),
            ("DATE", Some(ProjectFieldValue::Date(date))) => Some(date),
            ("TEXT" | "NUMBER" | "DATE", _) => Some(String::new()),
            _ => None,
        };
        let projects = &mut self.tasks.projects;
        projects.edit = Some(ProjectCellEdit {
            item_id: item_id.to_owned(),
            field_id: field_id.to_owned(),
            draft,
        });
        projects.input_focus = ProjectInputFocus::Cell;
    }

    pub(crate) fn projects_cancel_edit(&mut self) {
        let projects = &mut self.tasks.projects;
        projects.edit = None;
        if projects.input_focus == ProjectInputFocus::Cell {
            projects.input_focus = ProjectInputFocus::None;
        }
    }
}
