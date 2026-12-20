//! GitHub Projects v2 pane actions: project discovery, picker, view loading and editable cells.

use lumen_input::KeyInput;
use lumen_integrations::forge::{
    ProjectField, ProjectFieldValue, ProjectMutationValue, ProjectSummary, ProjectTable,
    ProjectViewSummary, clear_project_field, fetch_project_table, github_list_project_views,
    github_list_projects, parse_project_ref, picker_filter_projects, reorder_project_item,
    resolve_project_ref, update_project_field,
};

use super::model::{ProjectCellEdit, ProjectInputFocus};
use crate::State;
use crate::status::StatusMessage;

/// Longest picker / filter text kept, in characters.
const MAX_PICKER_CHARS: usize = 100;
/// Longest pasted reference kept, in characters.
const MAX_PASTE_CHARS: usize = 512;
/// Longest cell draft kept, in characters.
const MAX_CELL_CHARS: usize = 200;

impl State {
    /// Load accessible projects once when the Projects tab opens.
    pub(super) fn ensure_projects_loaded(&mut self) {
        let projects = &self.forge.tasks.projects;
        if !projects.loaded_once && !projects.loading_list {
            self.refresh_projects_list();
        }
    }

    /// Fetch the authenticated user's accessible projects.
    pub fn refresh_projects_list(&mut self) {
        let generation = self.forge.tasks.projects.list_generation.wrapping_add(1);
        let projects = &mut self.forge.tasks.projects;
        projects.list_generation = generation;
        projects.loaded_once = true;
        projects.loading_list = true;
        projects.list_error = None;
        self.spawn_task("projects list", github_list_projects, move |s, result| {
            if s.forge.tasks.projects.list_generation != generation {
                return;
            }
            let projects = &mut s.forge.tasks.projects;
            projects.loading_list = false;
            match result {
                Ok(list) => {
                    projects.list = list;
                    projects.list_error = None;
                }
                Err(err) => {
                    projects.list.clear();
                    projects.list_error = Some(err);
                }
            }
        });
    }

    /// Open or close the project picker popover.
    pub fn toggle_projects_picker(&mut self) {
        let open = !self.forge.tasks.projects.picker_open;
        let projects = &mut self.forge.tasks.projects;
        projects.picker_open = open;
        if open {
            projects.input_focus = ProjectInputFocus::None;
            projects.edit = None;
            projects.paste_error = None;
        } else {
            projects.input_focus = ProjectInputFocus::None;
        }
        if open {
            self.ensure_projects_loaded();
        }
    }

    pub fn close_projects_picker(&mut self) {
        self.forge.tasks.projects.picker_open = false;
        self.forge.tasks.projects.input_focus = ProjectInputFocus::None;
    }

    /// Put the keyboard in the picker search field.
    pub fn projects_focus_picker_search(&mut self) {
        self.forge.tasks.projects.input_focus = ProjectInputFocus::PickerSearch;
        self.forge.tasks.projects.edit = None;
    }

    /// Put the keyboard in the "add by URL or owner/number" field.
    pub fn projects_focus_paste(&mut self) {
        self.forge.tasks.projects.input_focus = ProjectInputFocus::Paste;
        self.forge.tasks.projects.edit = None;
        self.forge.tasks.projects.paste_error = None;
    }

    /// Put the keyboard in the table's local filter field.
    pub fn projects_focus_filter(&mut self) {
        self.forge.tasks.projects.input_focus = ProjectInputFocus::Filter;
        self.forge.tasks.projects.edit = None;
    }

    /// Keep focus in the open cell editor after a click inside the input.
    pub fn projects_focus_cell(&mut self) {
        if self.forge.tasks.projects.edit.is_some() {
            self.forge.tasks.projects.input_focus = ProjectInputFocus::Cell;
        }
    }

    /// Empty the table's local filter.
    pub fn projects_clear_search(&mut self) {
        self.forge.tasks.projects.search.clear();
    }

    /// Drop the keyboard focus from any Projects field.
    pub fn projects_blur(&mut self) {
        self.forge.tasks.projects.input_focus = ProjectInputFocus::None;
    }

    /// Pick the `index`-th project of the filtered picker list.
    pub fn projects_pick(&mut self, index: usize) {
        let list = picker_filter_projects(
            &self.forge.tasks.projects.list,
            &self.forge.tasks.projects.picker_query,
        );
        let Some(project) = list.into_iter().nth(index) else {
            return;
        };
        self.projects_select(project);
    }

    /// Select a project and load its views plus default (or preferred) view.
    pub fn projects_select(&mut self, project: ProjectSummary) {
        self.projects_select_preferred(project, None, None);
    }

    fn projects_select_preferred(
        &mut self,
        project: ProjectSummary,
        view_id: Option<String>,
        view_number: Option<u64>,
    ) {
        let generation = self.forge.tasks.projects.table_generation.wrapping_add(1);
        let projects = &mut self.forge.tasks.projects;
        projects.table_generation = generation;
        projects.active = Some(project.clone());
        projects.picker_open = false;
        projects.picker_query.clear();
        projects.paste_input.clear();
        projects.paste_error = None;
        projects.active_view = view_id.clone();
        projects.table = None;
        projects.table_error = None;
        projects.mutation_error = None;
        projects.edit = None;
        projects.input_focus = ProjectInputFocus::None;
        projects.table_loading = true;
        self.spawn_task(
            "project view",
            move || -> Result<(Vec<ProjectViewSummary>, ProjectTable), String> {
                let views = github_list_project_views(&project)?;
                let chosen = view_id
                    .or_else(|| {
                        view_number.and_then(|number| {
                            views
                                .iter()
                                .find(|view| view.number == number)
                                .map(|view| view.id.clone())
                        })
                    })
                    .or_else(|| {
                        views
                            .iter()
                            .find(|view| view.layout == "TABLE_LAYOUT")
                            .map(|view| view.id.clone())
                    })
                    .or_else(|| views.first().map(|view| view.id.clone()));
                let table = fetch_project_table(&project, chosen.as_deref())?;
                Ok((views, table))
            },
            move |s, result| {
                if s.forge.tasks.projects.table_generation != generation {
                    return;
                }
                let projects = &mut s.forge.tasks.projects;
                projects.table_loading = false;
                match result {
                    Ok((views, table)) => {
                        projects.views = views;
                        projects.active_view = Some(table.view.id.clone());
                        projects.table = Some(table);
                        projects.table_error = None;
                        projects.search.clear();
                    }
                    Err(err) => {
                        projects.views.clear();
                        projects.table = None;
                        projects.table_error = Some(err);
                    }
                }
            },
        );
    }

    /// Switch to another view of the active project.
    pub fn projects_select_view(&mut self, view_id: &str) {
        let Some(project) = self.forge.tasks.projects.active.clone() else {
            return;
        };
        let view_id = view_id.to_owned();
        self.projects_select_preferred(project, Some(view_id), None);
    }

    /// Reload the active project view (or the project list when none is active).
    pub fn projects_refresh(&mut self) {
        if let Some(project) = self.forge.tasks.projects.active.clone() {
            let view_id = self.forge.tasks.projects.active_view.clone();
            self.projects_select_preferred(project, view_id, None);
        } else {
            self.refresh_projects_list();
        }
    }

    /// Resolve the pasted project URL or `owner/number` and open it.
    pub fn projects_submit_paste(&mut self) {
        let input = self.forge.tasks.projects.paste_input.trim().to_owned();
        self.projects_submit_paste_with(&input);
    }

    /// Resolve `input` as a project reference and open it.
    pub fn projects_submit_paste_with(&mut self, input: &str) {
        if self.forge.tasks.projects.resolving {
            return;
        }
        let input = input.trim().to_owned();
        if input.is_empty() {
            return;
        }
        let Some(parsed) = parse_project_ref(&input) else {
            self.forge.tasks.projects.paste_error =
                Some("Expected a project URL or owner/number".to_owned());
            return;
        };
        let projects = &mut self.forge.tasks.projects;
        projects.paste_error = None;
        projects.resolving = true;
        let view_number = parsed.view_number;
        let generation = projects.table_generation;
        self.spawn_task(
            "project resolve",
            move || resolve_project_ref(&input),
            move |s, result| {
                let projects = &mut s.forge.tasks.projects;
                projects.resolving = false;
                match result {
                    Ok(project) => {
                        if !projects
                            .list
                            .iter()
                            .any(|known| known.key() == project.key())
                        {
                            projects.list.push(project.clone());
                        }
                        s.projects_select_preferred(project, None, view_number);
                    }
                    Err(err) => {
                        if projects.table_generation == generation {
                            projects.paste_error = Some(err);
                        }
                    }
                }
            },
        );
    }

    /// Open the project row's item in the system browser.
    pub fn projects_open_row(&mut self, index: usize) {
        let Some(row) = self
            .forge
            .tasks
            .projects
            .visible_rows()
            .into_iter()
            .nth(index)
        else {
            return;
        };
        if row.url.is_empty() || !crate::os::open_in_browser(&row.url) {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.task_has_no_link"));
        }
    }

    /// Find a field of the active table's selected view.
    fn project_field(&self, field_id: &str) -> Option<ProjectField> {
        self.forge
            .tasks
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
    pub fn projects_begin_edit(&mut self, item_id: &str, field_id: &str) {
        self.forge.tasks.projects.mutation_error = None;
        let Some(field) = self.project_field(field_id) else {
            return;
        };
        if !field.editable() {
            return;
        }
        let same = self
            .forge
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
            .forge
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
        let projects = &mut self.forge.tasks.projects;
        projects.edit = Some(ProjectCellEdit {
            item_id: item_id.to_owned(),
            field_id: field_id.to_owned(),
            draft,
        });
        projects.input_focus = ProjectInputFocus::Cell;
    }

    pub fn projects_cancel_edit(&mut self) {
        let projects = &mut self.forge.tasks.projects;
        projects.edit = None;
        if projects.input_focus == ProjectInputFocus::Cell {
            projects.input_focus = ProjectInputFocus::None;
        }
    }

    /// Commit the text/number/date draft of the open cell editor.
    pub fn projects_finish_edit(&mut self) {
        let Some(edit) = self.forge.tasks.projects.edit.clone() else {
            return;
        };
        let Some(draft) = edit.draft.clone() else {
            return;
        };
        let Some(field) = self.project_field(&edit.field_id) else {
            return;
        };
        let value = match field.data_type.as_str() {
            "NUMBER" => match draft.trim().parse::<f64>() {
                Ok(number) if number.is_finite() => ProjectMutationValue::Number(number),
                _ => {
                    self.forge.tasks.projects.mutation_error = Some("Enter a number".to_owned());
                    return;
                }
            },
            "DATE" => {
                let date = draft.trim();
                if !valid_date(date) {
                    self.forge.tasks.projects.mutation_error =
                        Some("Enter a date as YYYY-MM-DD".to_owned());
                    return;
                }
                ProjectMutationValue::Date(date.to_owned())
            }
            _ => ProjectMutationValue::Text(draft.trim().to_owned()),
        };
        self.projects_apply_value(edit.item_id, edit.field_id, value);
        self.projects_cancel_edit();
    }

    /// Choose a single-select option for the open cell editor.
    pub fn projects_set_option(&mut self, option_id: &str) {
        let Some(edit) = self.forge.tasks.projects.edit.clone() else {
            return;
        };
        self.projects_apply_value(
            edit.item_id,
            edit.field_id,
            ProjectMutationValue::SingleSelect(option_id.to_owned()),
        );
        self.projects_cancel_edit();
    }

    /// Choose an iteration for the open cell editor.
    pub fn projects_set_iteration(&mut self, iteration_id: &str) {
        let Some(edit) = self.forge.tasks.projects.edit.clone() else {
            return;
        };
        self.projects_apply_value(
            edit.item_id,
            edit.field_id,
            ProjectMutationValue::Iteration(iteration_id.to_owned()),
        );
        self.projects_cancel_edit();
    }

    /// Drop a board card (project item `item_id`) into the column `lane`: the option or
    /// iteration of the board field, or the "No ..." column (empty id) that clears the field.
    pub fn projects_move_card(&mut self, item_id: &str, lane: &str) -> bool {
        let Some(table) = self.forge.tasks.projects.table.clone() else {
            return false;
        };
        let Some(field) = table.view.board_field().cloned() else {
            return false;
        };
        if !field.editable() || !table.rows.iter().any(|row| row.id == item_id) {
            return false;
        }
        if lane.is_empty() {
            self.projects_clear_value(item_id, &field.id);
            return true;
        }
        let value = if field.single_select() {
            if !field.options.iter().any(|option| option.id == lane) {
                return false;
            }
            ProjectMutationValue::SingleSelect(lane.to_owned())
        } else if field.iteration_field() {
            if !field
                .iterations
                .iter()
                .any(|iteration| iteration.id == lane)
            {
                return false;
            }
            ProjectMutationValue::Iteration(lane.to_owned())
        } else {
            return false;
        };
        self.projects_apply_value(item_id.to_owned(), field.id, value);
        true
    }

    /// Reorder a board card within its lane, placing it before `before_id`. The previous card in
    /// the lane is sent as `afterId` to `updateProjectV2ItemPosition` (none: top of the lane).
    /// Returns false when the request is already busy, the cards are in different lanes or the
    /// target does not exist.
    pub fn projects_reorder_card(&mut self, item_id: &str, before_id: &str) -> bool {
        if item_id == before_id || self.forge.tasks.projects.pending_mutation {
            return false;
        }
        let Some(table) = self.forge.tasks.projects.table.clone() else {
            return false;
        };
        let Some(field) = table.view.board_field().cloned() else {
            return false;
        };
        let Some((order, after_id)) = reorder_rows(&table.rows, &field, item_id, before_id) else {
            return false;
        };
        let generation = self.forge.tasks.projects.table_generation;
        let project_id = table.project_id.clone();
        let original = table.rows.clone();
        let projects = &mut self.forge.tasks.projects;
        projects.pending_mutation = true;
        projects.mutation_error = None;
        if let Some(table) = projects.table.as_mut() {
            table.rows = order;
        }
        let item_for_task = item_id.to_owned();
        let after_for_task = after_id.clone();
        self.spawn_task(
            "project reorder",
            move || reorder_project_item(&project_id, &item_for_task, after_for_task.as_deref()),
            move |s, result| {
                if s.forge.tasks.projects.table_generation != generation {
                    return;
                }
                s.forge.tasks.projects.pending_mutation = false;
                match result {
                    Ok(()) => s.forge.tasks.projects.mutation_error = None,
                    Err(err) => {
                        s.forge.tasks.projects.mutation_error = Some(err);
                        if let Some(table) = s.forge.tasks.projects.table.as_mut() {
                            table.rows = original;
                        }
                    }
                }
            },
        );
        true
    }

    /// Clear the field of the open cell editor.
    pub fn projects_clear_edit_field(&mut self) {
        let Some(edit) = self.forge.tasks.projects.edit.clone() else {
            return;
        };
        self.projects_clear_value(&edit.item_id, &edit.field_id);
        self.projects_cancel_edit();
    }

    /// Clear one field of one row.
    pub fn projects_clear_value(&mut self, item_id: &str, field_id: &str) {
        let Some(table) = self.forge.tasks.projects.table.clone() else {
            return;
        };
        let generation = self.forge.tasks.projects.table_generation;
        let project_id = table.project_id.clone();
        let item_id = item_id.to_owned();
        let field_id = field_id.to_owned();
        let projects = &mut self.forge.tasks.projects;
        if projects.pending_mutation {
            return;
        }
        projects.pending_mutation = true;
        projects.mutation_error = None;
        if let Some(table) = projects.table.as_mut()
            && let Some(row) = table.rows.iter_mut().find(|row| row.id == item_id)
        {
            row.field_values.remove(&field_id);
        }
        let item_for_task = item_id.clone();
        let field_for_task = field_id.clone();
        self.spawn_task(
            "project clear",
            move || clear_project_field(&project_id, &item_for_task, &field_for_task),
            move |s, result| {
                if s.forge.tasks.projects.table_generation != generation {
                    return;
                }
                s.forge.tasks.projects.pending_mutation = false;
                if let Err(err) = result {
                    s.forge.tasks.projects.mutation_error = Some(err);
                }
            },
        );
    }

    fn projects_apply_value(
        &mut self,
        item_id: String,
        field_id: String,
        value: ProjectMutationValue,
    ) {
        let Some(table) = self.forge.tasks.projects.table.clone() else {
            return;
        };
        if self.forge.tasks.projects.pending_mutation {
            return;
        }
        let generation = self.forge.tasks.projects.table_generation;
        let project_id = table.project_id.clone();
        let field = table
            .view
            .fields
            .iter()
            .find(|field| field.id == field_id)
            .cloned();
        // Optimistic local update so the cell reflects the choice immediately.
        let optimistic = field.as_ref().map(|field| match &value {
            ProjectMutationValue::SingleSelect(option_id) => {
                let option = field.option(option_id);
                ProjectFieldValue::SingleSelect {
                    option_id: option_id.clone(),
                    name: option.map(|option| option.name.clone()).unwrap_or_default(),
                    color: option
                        .map(|option| option.color.clone())
                        .unwrap_or_default(),
                }
            }
            ProjectMutationValue::Iteration(iteration_id) => {
                let iteration = field.iteration(iteration_id);
                ProjectFieldValue::Iteration {
                    iteration_id: iteration_id.clone(),
                    title: iteration.map(|it| it.title.clone()).unwrap_or_default(),
                    start_date: iteration
                        .map(|it| it.start_date.clone())
                        .unwrap_or_default(),
                    duration: iteration.map(|it| it.duration).unwrap_or(0),
                }
            }
            ProjectMutationValue::Text(text) => ProjectFieldValue::Text(text.clone()),
            ProjectMutationValue::Number(number) => ProjectFieldValue::Number(*number),
            ProjectMutationValue::Date(date) => ProjectFieldValue::Date(date.clone()),
        });
        let projects = &mut self.forge.tasks.projects;
        projects.pending_mutation = true;
        projects.mutation_error = None;
        if let Some(table) = projects.table.as_mut()
            && let Some(row) = table.rows.iter_mut().find(|row| row.id == item_id)
            && let Some(value) = optimistic
        {
            row.field_values.insert(field_id.clone(), value);
        }
        let item_for_task = item_id.clone();
        let field_for_task = field_id.clone();
        let value_for_task = value.clone();
        self.spawn_task(
            "project field",
            move || {
                update_project_field(
                    &project_id,
                    &item_for_task,
                    &field_for_task,
                    &value_for_task,
                )
            },
            move |s, result| {
                if s.forge.tasks.projects.table_generation != generation {
                    return;
                }
                s.forge.tasks.projects.pending_mutation = false;
                match result {
                    Ok(()) => s.forge.tasks.projects.mutation_error = None,
                    Err(err) => s.forge.tasks.projects.mutation_error = Some(err),
                }
            },
        );
    }

    /// Keys while the Projects pane owns a text field or cell editor. True when consumed.
    pub(super) fn projects_key(&mut self, key: &KeyInput) -> bool {
        let focus = self.forge.tasks.projects.input_focus;
        match focus {
            ProjectInputFocus::None => false,
            ProjectInputFocus::PickerSearch => {
                match key {
                    KeyInput::Text(text) => {
                        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
                        let query = &mut self.forge.tasks.projects.picker_query;
                        if query.chars().count() + clean.chars().count() <= MAX_PICKER_CHARS {
                            query.push_str(&clean);
                        }
                    }
                    KeyInput::Backspace => {
                        self.forge.tasks.projects.picker_query.pop();
                    }
                    KeyInput::Enter | KeyInput::Newline => {
                        let list = picker_filter_projects(
                            &self.forge.tasks.projects.list,
                            &self.forge.tasks.projects.picker_query,
                        );
                        if let Some(project) = list.into_iter().next() {
                            self.projects_select(project);
                        }
                    }
                    KeyInput::Escape => {
                        self.forge.tasks.projects.input_focus = ProjectInputFocus::None;
                    }
                    _ => {}
                }
                true
            }
            ProjectInputFocus::Paste => {
                match key {
                    KeyInput::Text(text) => {
                        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
                        let paste = &mut self.forge.tasks.projects.paste_input;
                        if paste.chars().count() + clean.chars().count() <= MAX_PASTE_CHARS {
                            paste.push_str(&clean);
                        }
                        self.forge.tasks.projects.paste_error = None;
                    }
                    KeyInput::Backspace => {
                        self.forge.tasks.projects.paste_input.pop();
                        self.forge.tasks.projects.paste_error = None;
                    }
                    KeyInput::Enter | KeyInput::Newline => self.projects_submit_paste(),
                    KeyInput::Escape => {
                        self.forge.tasks.projects.input_focus = ProjectInputFocus::None;
                    }
                    _ => {}
                }
                true
            }
            ProjectInputFocus::Filter => {
                match key {
                    KeyInput::Text(text) => {
                        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
                        let search = &mut self.forge.tasks.projects.search;
                        if search.chars().count() + clean.chars().count() <= MAX_PICKER_CHARS {
                            search.push_str(&clean);
                        }
                    }
                    KeyInput::Backspace => {
                        self.forge.tasks.projects.search.pop();
                    }
                    KeyInput::Enter | KeyInput::Newline => {
                        self.forge.tasks.projects.input_focus = ProjectInputFocus::None;
                    }
                    KeyInput::Escape => {
                        self.forge.tasks.projects.search.clear();
                        self.forge.tasks.projects.input_focus = ProjectInputFocus::None;
                    }
                    _ => {}
                }
                true
            }
            ProjectInputFocus::Cell => {
                let Some(edit) = self.forge.tasks.projects.edit.clone() else {
                    self.forge.tasks.projects.input_focus = ProjectInputFocus::None;
                    return true;
                };
                match key {
                    KeyInput::Escape => self.projects_cancel_edit(),
                    KeyInput::Enter | KeyInput::Newline if edit.draft.is_some() => {
                        self.projects_finish_edit();
                    }
                    KeyInput::Text(text) if edit.draft.is_some() => {
                        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
                        if let Some(edit) = self.forge.tasks.projects.edit.as_mut()
                            && let Some(draft) = edit.draft.as_mut()
                            && draft.chars().count() + clean.chars().count() <= MAX_CELL_CHARS
                        {
                            draft.push_str(&clean);
                        }
                    }
                    KeyInput::Backspace if edit.draft.is_some() => {
                        if let Some(edit) = self.forge.tasks.projects.edit.as_mut()
                            && let Some(draft) = edit.draft.as_mut()
                        {
                            draft.pop();
                        }
                    }
                    _ => {}
                }
                true
            }
        }
    }
}

/// `YYYY-MM-DD` with a real calendar day.
fn valid_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let Ok(year) = text[0..4].parse::<i64>() else {
        return false;
    };
    let Ok(month) = text[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = text[8..10].parse::<u32>() else {
        return false;
    };
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    day <= max
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_must_be_calendar_days() {
        assert!(valid_date("2026-12-20"));
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date("2026-02-29"));
        assert!(!valid_date("2026-13-01"));
        assert!(!valid_date("2026-12-32"));
        assert!(!valid_date("2026/12/20"));
        assert!(!valid_date(""));
    }
}

/// Lane key of a row for the board field.
fn row_lane(row: &lumen_integrations::forge::ProjectRow, field: &ProjectField) -> String {
    match row.value(&field.id) {
        Some(ProjectFieldValue::SingleSelect { option_id, .. }) => option_id.clone(),
        Some(ProjectFieldValue::Iteration { iteration_id, .. }) => iteration_id.clone(),
        Some(value) => value.display(),
        None => String::new(),
    }
}

/// Move `item_id` before `before_id` inside their shared lane. Returns the new row order and the
/// previous card in the lane (the `afterId` sent to GitHub; `None` for the top of the lane).
fn reorder_rows(
    rows: &[lumen_integrations::forge::ProjectRow],
    field: &ProjectField,
    item_id: &str,
    before_id: &str,
) -> Option<(Vec<lumen_integrations::forge::ProjectRow>, Option<String>)> {
    let dragged = rows.iter().find(|row| row.id == item_id)?;
    let target = rows.iter().find(|row| row.id == before_id)?;
    let lane = row_lane(dragged, field);
    if lane != row_lane(target, field) {
        return None;
    }
    let mut order = rows.to_vec();
    let from = order.iter().position(|row| row.id == item_id)?;
    let dragged_row = order.remove(from);
    let target_index = order.iter().position(|row| row.id == before_id)?;
    let after_id = order[..target_index]
        .iter()
        .rev()
        .find(|row| row_lane(row, field) == lane)
        .map(|row| row.id.clone());
    order.insert(target_index, dragged_row);
    Some((order, after_id))
}

#[cfg(test)]
mod reorder_tests {
    use super::*;

    fn row(id: &str, lane: &str) -> lumen_integrations::forge::ProjectRow {
        let mut row = lumen_integrations::forge::ProjectRow {
            id: id.into(),
            title: id.into(),
            ..Default::default()
        };
        row.field_values.insert(
            "STATUS".into(),
            ProjectFieldValue::SingleSelect {
                option_id: lane.into(),
                name: lane.into(),
                color: String::new(),
            },
        );
        row
    }

    #[test]
    fn reorder_puts_the_card_before_the_target_within_its_lane() {
        let field = ProjectField {
            id: "STATUS".into(),
            name: "Status".into(),
            data_type: "SINGLE_SELECT".into(),
            ..Default::default()
        };
        let rows = vec![
            row("A", "todo"),
            row("B", "done"),
            row("C", "todo"),
            row("D", "todo"),
        ];
        // C before A -> top of the lane, no afterId.
        let (order, after) = reorder_rows(&rows, &field, "C", "A").unwrap();
        assert_eq!(
            order.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["C", "A", "B", "D"]
        );
        assert_eq!(after, None);
        // D before C -> after the previous todo in the lane (none: C is first todo).
        let (order, after) = reorder_rows(&rows, &field, "D", "C").unwrap();
        assert_eq!(
            order.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["A", "B", "D", "C"]
        );
        assert_eq!(after.as_deref(), Some("A"));
        // Reorder across lanes is refused.
        assert!(reorder_rows(&rows, &field, "A", "B").is_none());
        // Missing targets are refused.
        assert!(reorder_rows(&rows, &field, "X", "A").is_none());
        assert!(reorder_rows(&rows, &field, "A", "X").is_none());
    }
}
