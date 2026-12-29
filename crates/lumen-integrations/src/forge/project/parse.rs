//! GraphQL reply parsing.

use super::*;

pub(super) fn string_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

pub(super) fn u64_field(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

pub(super) fn owner_type_from(typename: &str) -> ProjectOwnerType {
    if typename == "Organization" {
        ProjectOwnerType::Organization
    } else {
        ProjectOwnerType::User
    }
}

pub(super) fn parse_project_node(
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

pub(super) fn parse_viewer_projects(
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

pub(super) fn parse_org_projects(data: &Value, projects: &mut Vec<ProjectSummary>) {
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

pub(super) fn parse_field(node: &Value) -> Option<ProjectField> {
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

pub(super) fn parse_field_list(value: Option<&Value>) -> Vec<ProjectField> {
    value
        .and_then(|list| list.get("nodes"))
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().filter_map(parse_field).collect())
        .unwrap_or_default()
}

pub(super) fn parse_view(node: &Value) -> Option<ProjectView> {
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

pub(super) fn parse_field_value(node: &Value) -> Option<(String, ProjectFieldValue)> {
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

pub(super) fn parse_row(node: &Value) -> Option<ProjectRow> {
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
