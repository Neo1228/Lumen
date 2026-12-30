//! Resolving a typed project reference.

use super::*;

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
