//! GitHub Projects v2 through `gh api graphql`: project discovery, view configuration, items
//! (table/board/roadmap data) and field mutations.

mod fetch;
mod parse;
mod queries;
mod resolve;
use self::fetch::{GqlVar, run_graphql};
pub use self::fetch::{
    clear_project_field, fetch_project_table, github_list_project_views, github_list_projects,
    picker_filter_projects, reorder_project_item, update_project_field,
};
use self::parse::{
    parse_org_projects, parse_row, parse_view, parse_viewer_projects, string_field, u64_field,
};
use self::queries::{
    CONFIG_QUERY, FIELD_FRAGMENT, ITEMS_QUERY, ORG_PROJECTS_QUERY, REF_QUERY, VERTICAL_SELECTION,
    VIEWER_PROJECTS_QUERY, VIEWS_QUERY,
};
pub use self::resolve::{parse_project_ref, resolve_project_ref};

use std::collections::BTreeMap;

use serde_json::Value;

use super::process::run_cli;
use super::{CLI_OUTPUT_CAP, CLI_TIMEOUT};

/// Which namespace owns a project.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectOwnerType {
    Organization,
    #[default]
    User,
}

impl ProjectOwnerType {
    pub fn root(self) -> &'static str {
        match self {
            Self::Organization => "organization",
            Self::User => "user",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "organization" | "org" => Some(Self::Organization),
            "user" => Some(Self::User),
            _ => None,
        }
    }
}

/// One accessible project in the picker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectSummary {
    pub id: String,
    pub owner: String,
    pub owner_type: ProjectOwnerType,
    pub number: u64,
    pub title: String,
    pub url: String,
}

impl ProjectSummary {
    /// Stable identity for settings/picker rows.
    pub fn key(&self) -> String {
        format!(
            "{}:{}:{}",
            self.owner_type.root(),
            self.owner.to_ascii_lowercase(),
            self.number
        )
    }
}

/// One view of a project (table, board or roadmap).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectViewSummary {
    pub id: String,
    pub number: u64,
    pub name: String,
    pub layout: String,
}

impl ProjectViewSummary {
    pub fn layout_label(&self) -> &'static str {
        match self.layout.as_str() {
            "TABLE_LAYOUT" => "Table",
            "BOARD_LAYOUT" => "Board",
            "ROADMAP_LAYOUT" => "Roadmap",
            _ => "Unsupported",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectFieldOption {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectIteration {
    pub id: String,
    pub title: String,
    pub start_date: String,
    pub duration: u32,
    pub completed: bool,
}

/// A field of the project view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectField {
    pub id: String,
    pub name: String,
    pub data_type: String,
    pub options: Vec<ProjectFieldOption>,
    pub iterations: Vec<ProjectIteration>,
}

impl ProjectField {
    pub fn single_select(&self) -> bool {
        self.data_type == "SINGLE_SELECT"
    }

    pub fn iteration_field(&self) -> bool {
        self.data_type == "ITERATION"
    }

    pub fn editable(&self) -> bool {
        matches!(
            self.data_type.as_str(),
            "SINGLE_SELECT" | "ITERATION" | "TEXT" | "NUMBER" | "DATE"
        )
    }

    pub fn option(&self, id: &str) -> Option<&ProjectFieldOption> {
        self.options.iter().find(|option| option.id == id)
    }

    pub fn iteration(&self, id: &str) -> Option<&ProjectIteration> {
        self.iterations.iter().find(|iteration| iteration.id == id)
    }
}

/// A value a project item carries for one field.
#[derive(Clone, Debug, PartialEq)]
pub enum ProjectFieldValue {
    SingleSelect {
        option_id: String,
        name: String,
        color: String,
    },
    Iteration {
        iteration_id: String,
        title: String,
        start_date: String,
        duration: u32,
    },
    Text(String),
    Number(f64),
    Date(String),
    Labels(Vec<String>),
    Users(Vec<String>),
}

impl ProjectFieldValue {
    pub fn display(&self) -> String {
        match self {
            Self::SingleSelect { name, .. } => name.clone(),
            Self::Iteration { title, .. } => title.clone(),
            Self::Text(text) => text.clone(),
            Self::Number(number) => {
                if number.fract() == 0.0 {
                    format!("{}", *number as i64)
                } else {
                    format!("{number}")
                }
            }
            Self::Date(date) => date.clone(),
            Self::Labels(labels) => labels.join(", "),
            Self::Users(users) => users.join(", "),
        }
    }

    pub fn single_select(&self) -> Option<(&str, &str)> {
        match self {
            Self::SingleSelect {
                option_id, name, ..
            } => Some((option_id, name)),
            _ => None,
        }
    }
}

/// One item of a project view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectRow {
    pub id: String,
    pub item_type: String,
    pub number: Option<u64>,
    pub title: String,
    pub url: String,
    pub state: String,
    pub repository: String,
    pub assignees: Vec<String>,
    pub labels: Vec<String>,
    pub field_values: BTreeMap<String, ProjectFieldValue>,
    pub updated_at: String,
}

impl ProjectRow {
    pub fn value(&self, field_id: &str) -> Option<&ProjectFieldValue> {
        self.field_values.get(field_id)
    }
}

/// A view with its fields and the items that belong to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectView {
    pub id: String,
    pub number: u64,
    pub name: String,
    pub layout: String,
    pub filter: String,
    pub fields: Vec<ProjectField>,
    pub group_by: Vec<String>,
    pub vertical_group_by: Vec<String>,
    pub sort_field: Option<String>,
    pub sort_desc: bool,
}

impl ProjectView {
    /// The field the board columns come from: the vertical group field when it is a select or
    /// iteration field, else the Status single-select, else the first single-select.
    pub fn board_field(&self) -> Option<&ProjectField> {
        for id in &self.vertical_group_by {
            if let Some(field) = self.fields.iter().find(|field| &field.id == id)
                && (field.single_select() || field.iteration_field())
            {
                return Some(field);
            }
        }
        let selects: Vec<&ProjectField> = self
            .fields
            .iter()
            .filter(|field| field.single_select())
            .collect();
        selects
            .iter()
            .find(|field| field.name.eq_ignore_ascii_case("status"))
            .copied()
            .or_else(|| selects.first().copied())
    }

    pub fn group_field(&self) -> Option<&ProjectField> {
        self.group_by
            .iter()
            .find_map(|id| self.fields.iter().find(|field| &field.id == id))
    }
}

/// A fetched project view: configuration plus rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectTable {
    pub project_id: String,
    pub owner: String,
    pub owner_type: ProjectOwnerType,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub view: ProjectView,
    pub rows: Vec<ProjectRow>,
    pub total_count: usize,
}

/// A parsed project reference from a URL or `owner/number`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectRef {
    pub owner: String,
    pub owner_type: Option<ProjectOwnerType>,
    pub number: u64,
    pub view_number: Option<u64>,
}

/// A field value edit to send to `updateProjectV2ItemFieldValue`.
#[derive(Clone, Debug, PartialEq)]
pub enum ProjectMutationValue {
    SingleSelect(String),
    Iteration(String),
    Text(String),
    Number(f64),
    Date(String),
}

#[cfg(test)]
use self::parse::parse_field;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_fields_with_options_and_iterations() {
        let field = parse_field(&json!({
            "__typename": "ProjectV2SingleSelectField",
            "id": "F1", "name": "Status", "dataType": "SINGLE_SELECT",
            "options": [{"id": "O1", "name": "Todo", "color": "GRAY"}, {"id": "O2", "name": "Done", "color": "GREEN"}]
        }))
        .unwrap();
        assert!(field.single_select());
        assert!(field.editable());
        assert_eq!(field.options.len(), 2);
        assert_eq!(field.option("O2").unwrap().name, "Done");

        let iteration = parse_field(&json!({
            "__typename": "ProjectV2IterationField",
            "id": "F2", "name": "Sprint", "dataType": "ITERATION",
            "configuration": {
                "completedIterations": [{"id": "I0", "title": "Sprint 0", "startDate": "2026-11-01", "duration": 14}],
                "iterations": [{"id": "I1", "title": "Sprint 1", "startDate": "2026-11-15", "duration": 14}]
            }
        }))
        .unwrap();
        assert!(iteration.iteration_field());
        assert_eq!(iteration.iterations.len(), 2);
        assert!(iteration.iterations[0].completed);
        assert_eq!(iteration.iteration("I1").unwrap().title, "Sprint 1");
    }
}
