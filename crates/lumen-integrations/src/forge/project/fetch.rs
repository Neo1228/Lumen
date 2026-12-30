//! Running queries and mutations.

use super::*;

pub(super) enum GqlVar<'a> {
    Str(&'a str),
    Int(i64),
    Float(f64),
}

pub(super) fn run_graphql(query: &str, vars: &[(&str, GqlVar<'_>)]) -> Result<Value, String> {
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

pub(super) fn choose_view(views: &[ProjectView], view_id: Option<&str>) -> Option<ProjectView> {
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

pub(super) fn config_views(
    project: &ProjectSummary,
) -> Result<(Vec<ProjectView>, String, String), String> {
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
