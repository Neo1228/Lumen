//! GitHub Projects v2 through `gh api graphql`: project discovery, view configuration, items
//! (table/board/roadmap data) and field mutations.

use std::collections::BTreeMap;

use serde_json::Value;

use super::process::run_cli;
use super::{CLI_OUTPUT_CAP, CLI_TIMEOUT};

const FIELD_FRAGMENT: &str = r#"
fragment FieldConfig on ProjectV2FieldConfiguration {
  __typename
  ... on ProjectV2Field { id name dataType }
  ... on ProjectV2SingleSelectField { id name dataType options { id name color } }
  ... on ProjectV2IterationField {
    id name dataType
    configuration {
      iterations { id title startDate duration }
      completedIterations { id title startDate duration }
    }
  }
}
"#;

const VIEWER_PROJECTS_QUERY: &str = r#"
query {
  viewer {
    login
    url
    projectsV2(first: 40) {
      nodes {
        id number title url
        owner { __typename ... on Organization { login } ... on User { login } }
      }
    }
  }
}
"#;

const ORG_PROJECTS_QUERY: &str = r#"
query {
  viewer {
    organizations(first: 20) {
      nodes {
        login
        projectsV2(first: 20) {
          nodes { id number title url }
        }
      }
    }
  }
}
"#;

const VIEWS_QUERY: &str = r#"
query($owner:String!, $num:Int!) {
  __ROOT__(login:$owner) {
    projectV2(number:$num) {
      id title url
      views(first: 20) {
        nodes { id number name layout }
      }
    }
  }
}
"#;

const CONFIG_QUERY: &str = r#"
query($owner:String!, $num:Int!) {
  __ROOT__(login:$owner) {
    projectV2(number:$num) {
      id title url
      views(first: 20) {
        nodes {
          id number name layout filter
          fields(first: 50) { nodes { ...FieldConfig } }
          groupByFields(first: 10) { nodes { ...FieldConfig } }
          __VERTICAL__
          sortByFields(first: 10) { nodes { direction field { ...FieldConfig } } }
        }
      }
    }
  }
}
__FRAGMENT__
"#;

const VERTICAL_SELECTION: &str = "verticalGroupByFields(first: 10) { nodes { ...FieldConfig } }";

const ITEMS_QUERY: &str = r#"
query(__AFTER_VAR__$owner:String!, $num:Int!, $q:String!, $first:Int!) {
  __ROOT__(login:$owner) {
    projectV2(number:$num) {
      items(first:$first__AFTER_ARG__, query:$q, orderBy:{field: POSITION, direction: ASC}) {
        totalCount
        pageInfo { hasNextPage endCursor }
        nodes {
          id type updatedAt
          content {
            __typename
            ... on Issue {
              number title url state
              repository { nameWithOwner }
              assignees(first: 5) { nodes { login } }
              labels(first: 10) { nodes { name } }
            }
            ... on PullRequest {
              number title url state isDraft
              repository { nameWithOwner }
              assignees(first: 5) { nodes { login } }
              labels(first: 10) { nodes { name } }
            }
            ... on DraftIssue { id title body }
          }
          fieldValues(first: 100) {
            nodes {
              __typename
              ... on ProjectV2ItemFieldSingleSelectValue { field { ...FieldConfig } name color optionId }
              ... on ProjectV2ItemFieldIterationValue { field { ...FieldConfig } title startDate duration iterationId }
              ... on ProjectV2ItemFieldTextValue { field { ...FieldConfig } text }
              ... on ProjectV2ItemFieldNumberValue { field { ...FieldConfig } number }
              ... on ProjectV2ItemFieldDateValue { field { ...FieldConfig } date }
              ... on ProjectV2ItemFieldLabelValue { field { ...FieldConfig } labels(first: 10) { nodes { name color } } }
              ... on ProjectV2ItemFieldUserValue { field { ...FieldConfig } users(first: 5) { nodes { login name avatarUrl } } }
            }
          }
        }
      }
    }
  }
}
__FRAGMENT__
"#;

const REF_QUERY: &str = r#"
query($owner:String!, $num:Int!) {
  __ROOT__(login:$owner) {
    projectV2(number:$num) { id title url }
  }
}
"#;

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

    pub fn renderable(&self) -> bool {
        matches!(
            self.layout.as_str(),
            "TABLE_LAYOUT" | "BOARD_LAYOUT" | "ROADMAP_LAYOUT"
        )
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

enum GqlVar<'a> {
    Str(&'a str),
    Int(i64),
    Float(f64),
}

fn string_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn u64_field(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn run_graphql(query: &str, vars: &[(&str, GqlVar<'_>)]) -> Result<Value, String> {
    let mut args: Vec<String> = vec![
        "api".to_owned(),
        "graphql".to_owned(),
        "-f".to_owned(),
        format!("query={query}"),
    ];
    for (key, value) in vars {
        match value {
            GqlVar::Str(text) => args.extend(["-f".to_owned(), format!("{key}={text}")]),
            GqlVar::Int(number) => args.extend(["-F".to_owned(), format!("{key}={number}")]),
            GqlVar::Float(number) => args.extend(["-F".to_owned(), format!("{key}={number}")]),
        }
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let stdout = run_cli("gh", &refs, None, CLI_TIMEOUT, CLI_OUTPUT_CAP).map_err(String::from)?;
    let value: Value = serde_json::from_str(&stdout)
        .map_err(|err| format!("invalid gh api graphql JSON: {err}"))?;
    if let Some(errors) = value.get("errors").and_then(Value::as_array) {
        let messages: Vec<String> = errors
            .iter()
            .filter_map(|entry| entry.get("message").and_then(Value::as_str))
            .map(str::trim)
            .filter(|message| !message.is_empty())
            .map(str::to_owned)
            .collect();
        if !messages.is_empty() {
            return Err(format!("GitHub GraphQL error: {}", messages.join("; ")));
        }
    }
    if !value.get("data").is_some_and(Value::is_object) {
        return Err("GitHub GraphQL response missing data".to_owned());
    }
    Ok(value)
}

fn owner_type_from(typename: &str) -> ProjectOwnerType {
    if typename == "Organization" {
        ProjectOwnerType::Organization
    } else {
        ProjectOwnerType::User
    }
}

fn parse_project_node(
    node: &Value,
    fallback_owner: &str,
    fallback_type: ProjectOwnerType,
) -> Option<ProjectSummary> {
    let id = string_field(node, "id");
    if id.is_empty() {
        return None;
    }
    let number = u64_field(node, "number");
    if number == 0 {
        return None;
    }
    let owner = node.get("owner");
    let owner_login = owner.map(|o| string_field(o, "login")).unwrap_or_default();
    let owner_login = if owner_login.is_empty() {
        fallback_owner.to_owned()
    } else {
        owner_login
    };
    let typename = owner
        .map(|o| string_field(o, "__typename"))
        .unwrap_or_default();
    let owner_type = if typename.is_empty() {
        fallback_type
    } else {
        owner_type_from(&typename)
    };
    Some(ProjectSummary {
        id,
        owner: owner_login,
        owner_type,
        number,
        title: string_field(node, "title"),
        url: string_field(node, "url"),
    })
}

fn parse_viewer_projects(
    data: &Value,
    projects: &mut Vec<ProjectSummary>,
) -> Result<String, String> {
    let viewer = data
        .get("viewer")
        .ok_or_else(|| "GitHub GraphQL response missing viewer".to_owned())?;
    let login = string_field(viewer, "login");
    let nodes = viewer
        .pointer("/projectsV2/nodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for node in nodes {
        if let Some(project) = parse_project_node(node, &login, ProjectOwnerType::User)
            && !projects.iter().any(|seen| seen.key() == project.key())
        {
            projects.push(project);
        }
    }
    Ok(login)
}

fn parse_org_projects(data: &Value, projects: &mut Vec<ProjectSummary>) {
    let orgs = data
        .pointer("/viewer/organizations/nodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for org in orgs {
        let login = string_field(org, "login");
        if login.is_empty() {
            continue;
        }
        let nodes = org
            .pointer("/projectsV2/nodes")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for node in nodes {
            if let Some(project) = parse_project_node(node, &login, ProjectOwnerType::Organization)
                && !projects.iter().any(|seen| seen.key() == project.key())
            {
                projects.push(project);
            }
        }
    }
}

/// Projects of the authenticated user and their organizations.
pub fn github_list_projects() -> Result<Vec<ProjectSummary>, String> {
    let viewer = run_graphql(VIEWER_PROJECTS_QUERY, &[])?;
    let data = viewer.get("data").cloned().unwrap_or(Value::Null);
    let mut projects = Vec::new();
    parse_viewer_projects(&data, &mut projects)?;
    if let Ok(orgs) = run_graphql(ORG_PROJECTS_QUERY, &[])
        && let Some(data) = orgs.get("data")
    {
        parse_org_projects(data, &mut projects);
    }
    Ok(projects)
}

/// Views of one project.
pub fn github_list_project_views(
    project: &ProjectSummary,
) -> Result<Vec<ProjectViewSummary>, String> {
    let query = VIEWS_QUERY.replace("__ROOT__", project.owner_type.root());
    let response = run_graphql(
        &query,
        &[
            ("owner", GqlVar::Str(&project.owner)),
            ("num", GqlVar::Int(project.number as i64)),
        ],
    )?;
    let data = response.get("data").cloned().unwrap_or(Value::Null);
    let nodes = data
        .pointer(&format!(
            "/{}/projectV2/views/nodes",
            project.owner_type.root()
        ))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    Ok(nodes
        .iter()
        .filter_map(|node| {
            let id = string_field(node, "id");
            if id.is_empty() {
                return None;
            }
            Some(ProjectViewSummary {
                id,
                number: u64_field(node, "number"),
                name: string_field(node, "name"),
                layout: string_field(node, "layout"),
            })
        })
        .collect())
}

fn parse_field(node: &Value) -> Option<ProjectField> {
    let id = string_field(node, "id");
    let name = string_field(node, "name");
    if id.is_empty() || name.is_empty() {
        return None;
    }
    let typename = string_field(node, "__typename");
    let data_type = {
        let raw = string_field(node, "dataType");
        if raw.is_empty() {
            match typename.as_str() {
                "ProjectV2SingleSelectField" => "SINGLE_SELECT".to_owned(),
                "ProjectV2IterationField" => "ITERATION".to_owned(),
                _ => String::new(),
            }
        } else {
            raw
        }
    };
    let options = node
        .get("options")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let id = string_field(entry, "id");
                    if id.is_empty() {
                        return None;
                    }
                    Some(ProjectFieldOption {
                        id,
                        name: string_field(entry, "name"),
                        color: string_field(entry, "color"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut iterations = Vec::new();
    if let Some(configuration) = node.get("configuration") {
        for (key, completed) in [("completedIterations", true), ("iterations", false)] {
            if let Some(entries) = configuration.get(key).and_then(Value::as_array) {
                for entry in entries {
                    let id = string_field(entry, "id");
                    if id.is_empty() {
                        continue;
                    }
                    iterations.push(ProjectIteration {
                        id,
                        title: string_field(entry, "title"),
                        start_date: string_field(entry, "startDate"),
                        duration: u64_field(entry, "duration") as u32,
                        completed,
                    });
                }
            }
        }
    }
    Some(ProjectField {
        id,
        name,
        data_type,
        options,
        iterations,
    })
}

fn parse_field_list(value: Option<&Value>) -> Vec<ProjectField> {
    value
        .and_then(|list| list.get("nodes"))
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().filter_map(parse_field).collect())
        .unwrap_or_default()
}

fn parse_view(node: &Value) -> Option<ProjectView> {
    let id = string_field(node, "id");
    if id.is_empty() {
        return None;
    }
    let fields = parse_field_list(node.get("fields"));
    let group_by = parse_field_list(node.get("groupByFields"))
        .into_iter()
        .map(|field| field.id)
        .collect();
    let vertical_group_by = parse_field_list(node.get("verticalGroupByFields"))
        .into_iter()
        .map(|field| field.id)
        .collect();
    let sort_nodes = node
        .pointer("/sortByFields/nodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let sort = sort_nodes.iter().find_map(|entry| {
        let field = entry.get("field")?;
        let field_id = string_field(field, "id");
        if field_id.is_empty() {
            None
        } else {
            Some((
                field_id,
                string_field(entry, "direction").eq_ignore_ascii_case("DESC"),
            ))
        }
    });
    Some(ProjectView {
        id,
        number: u64_field(node, "number"),
        name: string_field(node, "name"),
        layout: string_field(node, "layout"),
        filter: string_field(node, "filter"),
        fields,
        group_by,
        vertical_group_by,
        sort_field: sort.as_ref().map(|(id, _)| id.clone()),
        sort_desc: sort.is_some_and(|(_, desc)| desc),
    })
}

fn parse_field_value(node: &Value) -> Option<(String, ProjectFieldValue)> {
    let field_id = node
        .pointer("/field/id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if field_id.is_empty() {
        return None;
    }
    let typename = string_field(node, "__typename");
    let value = match typename.as_str() {
        "ProjectV2ItemFieldSingleSelectValue" => {
            let option_id = string_field(node, "optionId");
            if option_id.is_empty() {
                return None;
            }
            ProjectFieldValue::SingleSelect {
                option_id,
                name: string_field(node, "name"),
                color: string_field(node, "color"),
            }
        }
        "ProjectV2ItemFieldIterationValue" => {
            let iteration_id = string_field(node, "iterationId");
            if iteration_id.is_empty() {
                return None;
            }
            ProjectFieldValue::Iteration {
                iteration_id,
                title: string_field(node, "title"),
                start_date: string_field(node, "startDate"),
                duration: u64_field(node, "duration") as u32,
            }
        }
        "ProjectV2ItemFieldTextValue" => ProjectFieldValue::Text(string_field(node, "text")),
        "ProjectV2ItemFieldNumberValue" => {
            ProjectFieldValue::Number(node.get("number").and_then(Value::as_f64)?)
        }
        "ProjectV2ItemFieldDateValue" => ProjectFieldValue::Date(string_field(node, "date")),
        "ProjectV2ItemFieldLabelValue" => {
            let labels = node
                .pointer("/labels/nodes")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| string_field(entry, "name"))
                        .filter(|name| !name.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            ProjectFieldValue::Labels(labels)
        }
        "ProjectV2ItemFieldUserValue" => {
            let users = node
                .pointer("/users/nodes")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| string_field(entry, "login"))
                        .filter(|login| !login.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            ProjectFieldValue::Users(users)
        }
        _ => return None,
    };
    Some((field_id.to_owned(), value))
}

fn parse_row(node: &Value) -> Option<ProjectRow> {
    let id = string_field(node, "id");
    if id.is_empty() {
        return None;
    }
    let content = node.get("content");
    let item_type = content
        .map(|c| string_field(c, "__typename"))
        .unwrap_or_default();
    let title = content
        .map(|c| string_field(c, "title"))
        .unwrap_or_default();
    let url = content.map(|c| string_field(c, "url")).unwrap_or_default();
    let state = content
        .map(|c| string_field(c, "state"))
        .unwrap_or_default();
    let repository = content
        .and_then(|c| c.pointer("/repository/nameWithOwner"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let number = content
        .and_then(|c| c.get("number"))
        .and_then(Value::as_u64);
    let assignees = content
        .and_then(|c| c.pointer("/assignees/nodes"))
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| string_field(entry, "login"))
                .filter(|login| !login.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let labels = content
        .and_then(|c| c.pointer("/labels/nodes"))
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| string_field(entry, "name"))
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let mut field_values = BTreeMap::new();
    if let Some(nodes) = node.pointer("/fieldValues/nodes").and_then(Value::as_array) {
        for entry in nodes {
            if let Some((field_id, value)) = parse_field_value(entry) {
                field_values.insert(field_id, value);
            }
        }
    }
    Some(ProjectRow {
        id,
        item_type,
        number,
        title,
        url,
        state,
        repository,
        assignees,
        labels,
        field_values,
        updated_at: string_field(node, "updatedAt"),
    })
}

fn choose_view(views: &[ProjectView], view_id: Option<&str>) -> Option<ProjectView> {
    if let Some(id) = view_id
        && let Some(view) = views.iter().find(|view| view.id == id)
    {
        return Some(view.clone());
    }
    views
        .iter()
        .find(|view| view.layout == "TABLE_LAYOUT")
        .or_else(|| {
            views.iter().find(|view| {
                matches!(
                    view.layout.as_str(),
                    "TABLE_LAYOUT" | "BOARD_LAYOUT" | "ROADMAP_LAYOUT"
                )
            })
        })
        .or_else(|| views.first())
        .cloned()
}

fn config_views(project: &ProjectSummary) -> Result<(Vec<ProjectView>, String, String), String> {
    let root = project.owner_type.root();
    let run = |include_vertical: bool| -> Result<Value, String> {
        let vertical = if include_vertical {
            VERTICAL_SELECTION
        } else {
            ""
        };
        let query = CONFIG_QUERY
            .replace("__ROOT__", root)
            .replace("__VERTICAL__", vertical)
            .replace("__FRAGMENT__", FIELD_FRAGMENT);
        run_graphql(
            &query,
            &[
                ("owner", GqlVar::Str(&project.owner)),
                ("num", GqlVar::Int(project.number as i64)),
            ],
        )
    };
    let mut response = run(true);
    if let Err(err) = &response
        && err.contains("verticalGroupByFields")
    {
        response = run(false);
    }
    let response = response?;
    let data = response.get("data").cloned().unwrap_or(Value::Null);
    let project_node = data
        .pointer(&format!("/{root}/projectV2"))
        .ok_or_else(|| "Project not found.".to_owned())?;
    let title = {
        let title = string_field(project_node, "title");
        if title.is_empty() {
            project.title.clone()
        } else {
            title
        }
    };
    let url = {
        let url = string_field(project_node, "url");
        if url.is_empty() {
            project.url.clone()
        } else {
            url
        }
    };
    let views = project_node
        .pointer("/views/nodes")
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().filter_map(parse_view).collect())
        .unwrap_or_default();
    Ok((views, title, url))
}

/// Fetch a project view: configuration (fields, view layout) and every item row.
pub fn fetch_project_table(
    project: &ProjectSummary,
    view_id: Option<&str>,
) -> Result<ProjectTable, String> {
    let (views, title, url) = config_views(project)?;
    if views.is_empty() {
        return Err("Could not find the selected view.".to_owned());
    }
    let view = choose_view(&views, view_id)
        .ok_or_else(|| "Could not find the selected view.".to_owned())?;
    let root = project.owner_type.root();
    let mut rows = Vec::new();
    let mut total_count = 0usize;
    let mut after: Option<String> = None;
    for _page in 0..5 {
        let query = ITEMS_QUERY
            .replace("__ROOT__", root)
            .replace("__FRAGMENT__", FIELD_FRAGMENT)
            .replace(
                "__AFTER_ARG__",
                if after.is_some() {
                    ", after:$after"
                } else {
                    ""
                },
            )
            .replace(
                "__AFTER_VAR__",
                if after.is_some() {
                    "$after:String!, "
                } else {
                    ""
                },
            );
        let mut vars = vec![
            ("owner", GqlVar::Str(project.owner.as_str())),
            ("num", GqlVar::Int(project.number as i64)),
            ("q", GqlVar::Str(view.filter.as_str())),
            ("first", GqlVar::Int(100)),
        ];
        if let Some(cursor) = after.as_deref() {
            vars.push(("after", GqlVar::Str(cursor)));
        }
        let response = run_graphql(&query, &vars)?;
        let data = response.get("data").cloned().unwrap_or(Value::Null);
        let items = data
            .pointer(&format!("/{root}/projectV2/items"))
            .ok_or_else(|| "Project or view not found.".to_owned())?;
        total_count = items
            .get("totalCount")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(total_count);
        if let Some(nodes) = items.get("nodes").and_then(Value::as_array) {
            rows.extend(nodes.iter().filter_map(parse_row));
        }
        let has_next = items
            .pointer("/pageInfo/hasNextPage")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cursor = items
            .pointer("/pageInfo/endCursor")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if !has_next || cursor.is_none() || rows.len() >= 500 {
            break;
        }
        after = cursor;
    }
    let count = total_count.max(rows.len());
    Ok(ProjectTable {
        project_id: project.id.clone(),
        owner: project.owner.clone(),
        owner_type: project.owner_type,
        number: project.number,
        title,
        url,
        view,
        rows,
        total_count: count,
    })
}

/// Parse a project URL or `owner/number` shorthand.
pub fn parse_project_ref(input: &str) -> Option<ProjectRef> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return None;
    }
    if trimmed.contains("://") {
        let rest = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))?;
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host = authority.rsplit('@').next().unwrap_or(authority);
        let host = host.split(':').next().unwrap_or(host);
        if host.is_empty() || !host.contains('.') {
            return None;
        }
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let (owner_type, owner, number, view_number) = match parts.as_slice() {
            ["orgs", owner, "projects", number] => (
                Some(ProjectOwnerType::Organization),
                *owner,
                number.parse::<u64>().ok()?,
                None,
            ),
            ["users", owner, "projects", number] => (
                Some(ProjectOwnerType::User),
                *owner,
                number.parse::<u64>().ok()?,
                None,
            ),
            ["orgs", owner, "projects", number, "views", view] => (
                Some(ProjectOwnerType::Organization),
                *owner,
                number.parse::<u64>().ok()?,
                Some(view.parse::<u64>().ok()?),
            ),
            ["users", owner, "projects", number, "views", view] => (
                Some(ProjectOwnerType::User),
                *owner,
                number.parse::<u64>().ok()?,
                Some(view.parse::<u64>().ok()?),
            ),
            _ => return None,
        };
        if owner.is_empty() || number == 0 {
            return None;
        }
        return Some(ProjectRef {
            owner: owner.to_owned(),
            owner_type,
            number,
            view_number,
        });
    }
    let (owner, number) = trimmed.split_once('/')?;
    let owner = owner.trim();
    let number = number.trim();
    let number = number.parse::<u64>().ok()?;
    if owner.is_empty() || owner.contains(char::is_whitespace) || number == 0 {
        return None;
    }
    Some(ProjectRef {
        owner: owner.to_owned(),
        owner_type: None,
        number,
        view_number: None,
    })
}

/// Resolve a pasted project URL or `owner/number` to a project summary.
pub fn resolve_project_ref(input: &str) -> Result<ProjectSummary, String> {
    let parsed = parse_project_ref(input)
        .ok_or_else(|| "Expected a project URL or owner/number".to_owned())?;
    let candidates: Vec<ProjectOwnerType> = match parsed.owner_type {
        Some(kind) => vec![kind],
        None => vec![ProjectOwnerType::Organization, ProjectOwnerType::User],
    };
    let mut last_error = String::new();
    for owner_type in candidates {
        let root = owner_type.root();
        let query = REF_QUERY.replace("__ROOT__", root);
        match run_graphql(
            &query,
            &[
                ("owner", GqlVar::Str(&parsed.owner)),
                ("num", GqlVar::Int(parsed.number as i64)),
            ],
        ) {
            Ok(response) => {
                let data = response.get("data").cloned().unwrap_or(Value::Null);
                if let Some(node) = data.pointer(&format!("/{root}/projectV2"))
                    && let Some(id) = node.get("id").and_then(Value::as_str)
                    && !id.is_empty()
                {
                    return Ok(ProjectSummary {
                        id: id.to_owned(),
                        owner: parsed.owner.clone(),
                        owner_type,
                        number: parsed.number,
                        title: string_field(node, "title"),
                        url: string_field(node, "url"),
                    });
                }
                last_error = "Project not found.".to_owned();
            }
            Err(err) => last_error = err,
        }
    }
    Err(if last_error.is_empty() {
        "Project not found.".to_owned()
    } else {
        last_error
    })
}

/// Case-insensitive filter of picker rows on title, owner and number.
pub fn picker_filter_projects(projects: &[ProjectSummary], query: &str) -> Vec<ProjectSummary> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return projects.to_vec();
    }
    projects
        .iter()
        .filter(|project| {
            project.title.to_lowercase().contains(&query)
                || project.owner.to_lowercase().contains(&query)
                || project.number.to_string().contains(&query)
                || format!("{}/{}", project.owner, project.number)
                    .to_lowercase()
                    .contains(&query)
        })
        .cloned()
        .collect()
}

/// Update one field value of a project item (`updateProjectV2ItemFieldValue`).
pub fn update_project_field(
    project_id: &str,
    item_id: &str,
    field_id: &str,
    value: &ProjectMutationValue,
) -> Result<(), String> {
    if project_id.is_empty() || item_id.is_empty() || field_id.is_empty() {
        return Err("Missing project ids.".to_owned());
    }
    let (fragment, ty, gql_value) = match value {
        ProjectMutationValue::SingleSelect(option) => (
            "singleSelectOptionId: $value",
            "String!",
            GqlVar::Str(option.as_str()),
        ),
        ProjectMutationValue::Iteration(iteration) => (
            "iterationId: $value",
            "String!",
            GqlVar::Str(iteration.as_str()),
        ),
        ProjectMutationValue::Text(text) => ("text: $value", "String!", GqlVar::Str(text.as_str())),
        ProjectMutationValue::Number(number) => {
            ("number: $value", "Float!", GqlVar::Float(*number))
        }
        ProjectMutationValue::Date(date) => ("date: $value", "Date!", GqlVar::Str(date.as_str())),
    };
    let mutation = format!(
        "mutation($projectId:ID!, $itemId:ID!, $fieldId:ID!, $value:{ty}) {{ updateProjectV2ItemFieldValue(input: {{ projectId: $projectId itemId: $itemId fieldId: $fieldId value: {{ {fragment} }} }}) {{ projectV2Item {{ id }} }} }}"
    );
    let vars = [
        ("projectId", GqlVar::Str(project_id)),
        ("itemId", GqlVar::Str(item_id)),
        ("fieldId", GqlVar::Str(field_id)),
        ("value", gql_value),
    ];
    run_graphql(&mutation, &vars).map(|_| ())
}

/// Move one project item with `updateProjectV2ItemPosition`: `after_id` places it directly after
/// that item; `None` places it at the top of the project view (first within its board column).
pub fn reorder_project_item(
    project_id: &str,
    item_id: &str,
    after_id: Option<&str>,
) -> Result<(), String> {
    if project_id.is_empty() || item_id.is_empty() {
        return Err("Missing project ids.".to_owned());
    }
    let (decl, field, vars) = match after_id.filter(|id| !id.is_empty()) {
        Some(after) => (
            "$projectId:ID!, $itemId:ID!, $afterId:ID",
            "afterId: $afterId",
            vec![
                ("projectId", GqlVar::Str(project_id)),
                ("itemId", GqlVar::Str(item_id)),
                ("afterId", GqlVar::Str(after)),
            ],
        ),
        None => (
            "$projectId:ID!, $itemId:ID!",
            "",
            vec![
                ("projectId", GqlVar::Str(project_id)),
                ("itemId", GqlVar::Str(item_id)),
            ],
        ),
    };
    let mutation = format!(
        "mutation({decl}) {{ updateProjectV2ItemPosition(input: {{ projectId: $projectId itemId: $itemId {field} }}) {{ clientMutationId }} }}"
    );
    run_graphql(&mutation, &vars).map(|_| ())
}

/// Clear one field value of a project item (`clearProjectV2ItemFieldValue`).
pub fn clear_project_field(project_id: &str, item_id: &str, field_id: &str) -> Result<(), String> {
    if project_id.is_empty() || item_id.is_empty() || field_id.is_empty() {
        return Err("Missing project ids.".to_owned());
    }
    let mutation = "mutation($projectId:ID!, $itemId:ID!, $fieldId:ID!) { clearProjectV2ItemFieldValue(input: { projectId: $projectId itemId: $itemId fieldId: $fieldId }) { projectV2Item { id } } }";
    let vars = [
        ("projectId", GqlVar::Str(project_id)),
        ("itemId", GqlVar::Str(item_id)),
        ("fieldId", GqlVar::Str(field_id)),
    ];
    run_graphql(mutation, &vars).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_project_ref_urls_and_shorthand() {
        let url = parse_project_ref("https://github.com/orgs/acme/projects/7/views/2").unwrap();
        assert_eq!(url.owner, "acme");
        assert_eq!(url.owner_type, Some(ProjectOwnerType::Organization));
        assert_eq!(url.number, 7);
        assert_eq!(url.view_number, Some(2));
        let user = parse_project_ref("https://github.com/users/mira/projects/3").unwrap();
        assert_eq!(user.owner_type, Some(ProjectOwnerType::User));
        assert_eq!(user.number, 3);
        let bare = parse_project_ref("acme/12").unwrap();
        assert_eq!(bare.owner, "acme");
        assert_eq!(bare.owner_type, None);
        assert_eq!(bare.number, 12);
        for bad in [
            "",
            "acme",
            "acme/0",
            "acme/x",
            "https://github.com/acme/projects/7/evil",
            "https://github.com/orgs/acme/projects/7evil",
            "ftp://github.com/orgs/acme/projects/7",
        ] {
            assert!(parse_project_ref(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn parses_viewer_and_org_project_nodes() {
        let data = json!({
            "viewer": {
                "login": "mira",
                "projectsV2": {"nodes": [
                    {"id": "P1", "number": 4, "title": "Roadmap", "url": "u1",
                     "owner": {"__typename": "User", "login": "mira"}},
                    {"id": "P2", "number": 5, "title": "Org board", "url": "u2",
                     "owner": {"__typename": "Organization", "login": "acme"}}
                ]}
            }
        });
        let mut projects = Vec::new();
        assert_eq!(parse_viewer_projects(&data, &mut projects).unwrap(), "mira");
        assert_eq!(projects.len(), 2);
        assert_eq!(projects[0].owner_type, ProjectOwnerType::User);
        assert_eq!(projects[1].owner_type, ProjectOwnerType::Organization);
        let orgs = json!({"data": {"viewer": {"organizations": {"nodes": [
            {"login": "acme", "projectsV2": {"nodes": [
                {"id": "P2", "number": 5, "title": "Org board", "url": "u2"},
                {"id": "P3", "number": 9, "title": "Backlog", "url": "u3"}
            ]}}
        ]}}}});
        parse_org_projects(&orgs["data"], &mut projects);
        assert_eq!(projects.len(), 3);
        assert_eq!(projects[2].owner, "acme");
        assert_eq!(projects[2].owner_type, ProjectOwnerType::Organization);
    }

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

    #[test]
    fn parses_view_config_and_board_field_choice() {
        let view = parse_view(&json!({
            "id": "V1", "number": 1, "name": "Table", "layout": "TABLE_LAYOUT", "filter": "is:open",
            "fields": {"nodes": [
                {"__typename": "ProjectV2Field", "id": "TITLE", "name": "Title", "dataType": "TITLE"},
                {"__typename": "ProjectV2SingleSelectField", "id": "STATUS", "name": "Status", "dataType": "SINGLE_SELECT",
                 "options": [{"id": "TODO", "name": "Todo", "color": "GRAY"}]}
            ]},
            "groupByFields": {"nodes": [{"__typename": "ProjectV2SingleSelectField", "id": "STATUS", "name": "Status", "dataType": "SINGLE_SELECT"}]},
            "verticalGroupByFields": {"nodes": []},
            "sortByFields": {"nodes": [{"direction": "DESC", "field": {"id": "TITLE", "name": "Title", "dataType": "TITLE"}}]}
        }))
        .unwrap();
        assert_eq!(view.fields.len(), 2);
        assert_eq!(view.group_by, vec!["STATUS"]);
        assert_eq!(view.sort_field.as_deref(), Some("TITLE"));
        assert!(view.sort_desc);
        assert_eq!(view.board_field().unwrap().id, "STATUS");
        assert_eq!(view.group_field().unwrap().id, "STATUS");
    }

    #[test]
    fn parses_item_rows_and_field_values() {
        let row = parse_row(&json!({
            "id": "ITEM1", "type": "ISSUE", "updatedAt": "2026-12-19T10:00:00Z",
            "content": {
                "__typename": "Issue", "number": 42, "title": "Fix crash", "url": "https://x/42",
                "state": "OPEN", "repository": {"nameWithOwner": "acme/lumen"},
                "assignees": {"nodes": [{"login": "mira"}]},
                "labels": {"nodes": [{"name": "bug"}]}
            },
            "fieldValues": {"nodes": [
                {"__typename": "ProjectV2ItemFieldSingleSelectValue",
                 "field": {"id": "STATUS"}, "name": "In progress", "color": "YELLOW", "optionId": "O2"},
                {"__typename": "ProjectV2ItemFieldTextValue",
                 "field": {"id": "NOTE"}, "text": "ship it"},
                {"__typename": "ProjectV2ItemFieldNumberValue",
                 "field": {"id": "PTS"}, "number": 3.0},
                {"__typename": "ProjectV2ItemFieldDateValue",
                 "field": {"id": "DUE"}, "date": "2026-12-31"},
                {"__typename": "ProjectV2ItemFieldIterationValue",
                 "field": {"id": "SPRINT"}, "title": "Sprint 1", "startDate": "2026-12-01", "duration": 14, "iterationId": "I1"},
                {"__typename": "ProjectV2ItemFieldLabelValue",
                 "field": {"id": "LABELS"}, "labels": {"nodes": [{"name": "bug"}]}},
                {"__typename": "ProjectV2ItemFieldUserValue",
                 "field": {"id": "PEOPLE"}, "users": {"nodes": [{"login": "jun"}]}}
            ]}
        }))
        .unwrap();
        assert_eq!(row.number, Some(42));
        assert_eq!(row.title, "Fix crash");
        assert_eq!(row.repository, "acme/lumen");
        assert_eq!(row.assignees, vec!["mira"]);
        assert_eq!(row.labels, vec!["bug"]);
        assert_eq!(
            row.value("STATUS").unwrap().single_select(),
            Some(("O2", "In progress"))
        );
        assert_eq!(row.value("NOTE").unwrap().display(), "ship it");
        assert_eq!(row.value("PTS").unwrap().display(), "3");
        assert_eq!(row.value("DUE").unwrap().display(), "2026-12-31");
        assert_eq!(row.value("SPRINT").unwrap().display(), "Sprint 1");
        assert_eq!(row.value("PEOPLE").unwrap().display(), "jun");
    }

    #[test]
    fn filters_picker_projects_by_title_owner_and_number() {
        let projects = vec![
            ProjectSummary {
                id: "1".into(),
                owner: "acme".into(),
                owner_type: ProjectOwnerType::Organization,
                number: 7,
                title: "Roadmap".into(),
                url: String::new(),
            },
            ProjectSummary {
                id: "2".into(),
                owner: "mira".into(),
                owner_type: ProjectOwnerType::User,
                number: 12,
                title: "Backlog".into(),
                url: String::new(),
            },
        ];
        assert_eq!(picker_filter_projects(&projects, "").len(), 2);
        assert_eq!(picker_filter_projects(&projects, "road")[0].id, "1");
        assert_eq!(picker_filter_projects(&projects, "mira")[0].id, "2");
        assert_eq!(picker_filter_projects(&projects, "12")[0].id, "2");
        assert!(picker_filter_projects(&projects, "nope").is_empty());
    }
}
