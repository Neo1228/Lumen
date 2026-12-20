//! Linear GraphQL.

use serde::Deserialize;
use serde_json::{Value, json};

use super::json::{lenient, object, objects, objects_at, text};
use super::net::{self, env_nonempty};
use super::{CreatedItem, IssueItem, clamp_limit, or_else_empty};
use crate::error::{IntegrationsError, ResultExt};

const ENDPOINT: &str = "https://api.linear.app/graphql";
const ISSUES_QUERY: &str = "query Issues($first: Int!, $filter: IssueFilter) { issues(first: $first, filter: $filter) { nodes { id identifier title state { name } url updatedAt labels { nodes { name } } assignee { name } creator { name } } } }";
const TEAM_BY_KEY_QUERY: &str = "query TeamByKey($key: String!) { teams(first: 1, filter: { key: { eqIgnoreCase: $key } }) { nodes { id } } }";
const CREATE_MUTATION: &str = "mutation IssueCreate($input: IssueCreateInput!) { issueCreate(input: $input) { success issue { id identifier title url } } }";

/// The `Authorization` value: `LINEAR_API_KEY`, else the selected Linear account's token (an OAuth
/// access token is sent as `Bearer`).
fn api_key() -> Result<String, IntegrationsError> {
    if let Some(key) = env_nonempty("LINEAR_API_KEY") {
        return Ok(key);
    }
    if let Some(cred) = crate::accounts::credential(crate::accounts::Provider::Linear, "") {
        return Ok(if cred.account.auth == crate::accounts::AuthKind::OAuth {
            format!("Bearer {}", cred.secret)
        } else {
            cred.secret
        });
    }
    Err(IntegrationsError::Config(
        "Linear is not configured: connect it under Settings > Integrations, or set LINEAR_API_KEY"
            .to_owned(),
    ))
}

/// Whether a Linear API key is available (environment or a connected account).
pub fn linear_configured() -> bool {
    api_key().is_ok()
}

fn error_message(value: &Value) -> Option<String> {
    let messages: Vec<&str> = value
        .get("errors")?
        .as_array()?
        .iter()
        .filter_map(|entry| entry.get("message")?.as_str())
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .collect();
    (!messages.is_empty()).then(|| messages.join("; "))
}

fn graphql(key: &str, query: &str, variables: Value) -> Result<Value, IntegrationsError> {
    let body = json!({ "query": query, "variables": variables });
    let (status, text) = net::finish(
        "Linear",
        net::agent()
            .post(ENDPOINT)
            .header("Authorization", key)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send_json(&body),
    )?;
    if !net::is_success(status) {
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|value| error_message(&value))
            .unwrap_or_else(|| {
                lumen_core::textutil::truncate_with(text.trim(), super::ERROR_TEXT_CHARS, "…")
            });
        return Err(IntegrationsError::Http(format!(
            "Linear HTTP {status}: {detail}"
        )));
    }
    let value: Value = serde_json::from_str(&text).ctx("invalid Linear JSON response")?;
    match error_message(&value) {
        Some(message) => Err(format!("Linear API error: {message}").into()),
        None => Ok(value),
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Named {
    #[serde(deserialize_with = "text")]
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Labels {
    #[serde(deserialize_with = "lenient")]
    nodes: Vec<Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Node {
    #[serde(deserialize_with = "text")]
    id: String,
    #[serde(deserialize_with = "text")]
    identifier: String,
    #[serde(deserialize_with = "text")]
    title: String,
    #[serde(deserialize_with = "text")]
    url: String,
    #[serde(deserialize_with = "object")]
    state: Named,
    #[serde(deserialize_with = "object")]
    labels: Labels,
    #[serde(deserialize_with = "object")]
    assignee: Named,
    #[serde(deserialize_with = "object")]
    creator: Named,
    #[serde(rename = "updatedAt", deserialize_with = "text")]
    updated_at: String,
}

impl From<Node> for IssueItem {
    fn from(node: Node) -> Self {
        Self {
            id: or_else_empty(node.identifier, node.id),
            title: node.title,
            state: node.state.name,
            url: node.url,
            labels: objects::<Named>(node.labels.nodes)
                .into_iter()
                .map(|label| label.name)
                .filter(|name| !name.is_empty())
                .collect(),
            assignee: node.assignee.name.clone(),
            assignees: Some(node.assignee.name)
                .filter(|name| !name.is_empty())
                .into_iter()
                .collect(),
            author: node.creator.name,
            updated_at: node.updated_at,
            source: "linear".to_owned(),
        }
    }
}

fn parse_issues(mut value: Value) -> Vec<IssueItem> {
    objects_at::<Node>(&mut value, "/data/issues/nodes")
        .into_iter()
        .map(IssueItem::from)
        .collect()
}

/// `ENG-123` as (`ENG`, 123): how Linear names an issue, which `IssueFilter` cannot query as
/// one field (there is no `identifier` filter), only as a team key plus an issue number.
fn split_identifier(query: &str) -> Option<(&str, u32)> {
    let (team, number) = query.rsplit_once('-')?;
    let team_ok = !team.is_empty()
        && team.len() <= 16
        && team.chars().all(|ch| ch.is_ascii_alphanumeric())
        && team.starts_with(|ch: char| ch.is_ascii_alphabetic());
    let number = number
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| number.parse().ok())
        .flatten()?;
    team_ok.then_some((team, number))
}

/// The `IssueFilter` for a free-text `query`: title or description contains it, or it names an
/// issue (`ENG-123`). An empty query lists recent issues (no filter).
fn issues_filter(query: &str) -> Value {
    let query = query.trim();
    if query.is_empty() {
        return Value::Null;
    }
    let mut any = vec![
        json!({ "title": { "containsIgnoreCase": query } }),
        json!({ "description": { "containsIgnoreCase": query } }),
    ];
    if let Some((team, number)) = split_identifier(query) {
        any.push(json!({
            "and": [
                { "team": { "key": { "eqIgnoreCase": team } } },
                { "number": { "eq": number } }
            ]
        }));
    }
    json!({ "or": any })
}

/// Search Linear issues with a free-text query (or list recent issues when empty).
pub fn linear_issues(query: &str, limit: usize) -> Result<Vec<IssueItem>, String> {
    let key = api_key()?;
    let variables = json!({ "first": clamp_limit(limit), "filter": issues_filter(query) });
    Ok(parse_issues(graphql(&key, ISSUES_QUERY, variables)?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CreateResult {
    #[serde(deserialize_with = "lenient")]
    success: bool,
    #[serde(deserialize_with = "object")]
    issue: Option<Node>,
}

/// A Linear id: a UUID, 8-4-4-4-12 hex digits. Anything else is taken to be a team key (`ENG`).
fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// `team` as the id `issueCreate` needs: UUIDs pass through, a team key is looked up.
fn resolve_team_id(key: &str, team: &str) -> Result<String, IntegrationsError> {
    if is_uuid(team) {
        return Ok(team.to_owned());
    }
    let mut value = graphql(key, TEAM_BY_KEY_QUERY, json!({ "key": team }))?;
    let nodes = value
        .pointer_mut("/data/teams/nodes")
        .map(Value::take)
        .unwrap_or(Value::Null);
    nodes
        .get(0)
        .and_then(|node| node.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| IntegrationsError::Config(format!("no Linear team with key '{team}'")))
}

/// Create a Linear issue in `team_id` (a team UUID or a team key such as `ENG`).
pub fn linear_create_issue(
    title: &str,
    description: &str,
    team_id: &str,
) -> Result<CreatedItem, String> {
    if title.trim().is_empty() {
        return Err("issue title is required".to_owned());
    }
    let team_id = team_id.trim();
    if team_id.is_empty() {
        return Err("team id is required".to_owned());
    }
    let key = api_key()?;
    let team_id = resolve_team_id(&key, team_id)?;
    let variables = json!({
        "input": { "teamId": team_id, "title": title, "description": description }
    });
    let mut value = graphql(&key, CREATE_MUTATION, variables)?;
    let result = value
        .pointer_mut("/data/issueCreate")
        .map(Value::take)
        .ok_or_else(|| "unexpected Linear issueCreate response".to_owned())?;
    created_from(title, result).map_err(String::from)
}

fn created_from(title: &str, result: Value) -> Result<CreatedItem, IntegrationsError> {
    let result: CreateResult = serde_json::from_value(result).unwrap_or_default();
    let issue = result.issue.filter(|_| result.success).ok_or_else(|| {
        IntegrationsError::Message("Linear issueCreate did not return an issue".to_owned())
    })?;
    Ok(CreatedItem {
        id: or_else_empty(issue.identifier, issue.id),
        title: or_else_empty(issue.title, title.to_owned()),
        url: issue.url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_filters_use_only_fields_linear_defines() {
        assert_eq!(issues_filter("  "), Value::Null);
        let filter = issues_filter("login bug");
        let clauses = filter["or"].as_array().expect("or list");
        assert_eq!(clauses.len(), 2);
        assert_eq!(clauses[0]["title"]["containsIgnoreCase"], "login bug");
        assert_eq!(clauses[1]["description"]["containsIgnoreCase"], "login bug");
        // `IssueFilter` has no `identifier` field: naming it fails the whole query.
        assert!(!filter.to_string().contains("identifier"), "{filter}");
    }

    #[test]
    fn team_ids_are_uuids_and_everything_else_is_a_key() {
        assert!(is_uuid("0a1b2c3d-4e5f-6789-abcd-ef0123456789"));
        for key in [
            "ENG",
            "eng-1",
            "0a1b2c3d-4e5f-6789-abcd-ef012345678",
            "",
            "0a1b2c3d-4e5f-6789-abcd-ef012345678g",
        ] {
            assert!(!is_uuid(key), "{key}");
        }
    }

    #[test]
    fn an_issue_identifier_becomes_team_key_and_number() {
        let filter = issues_filter("eng-123");
        let clauses = filter["or"].as_array().expect("or list");
        assert_eq!(clauses.len(), 3);
        assert_eq!(clauses[2]["and"][0]["team"]["key"]["eqIgnoreCase"], "eng");
        assert_eq!(clauses[2]["and"][1]["number"]["eq"], 123);
        for not_an_id in ["eng-", "-12", "eng-1a", "x y-1", "1ab-2", "login-bug"] {
            assert_eq!(split_identifier(not_an_id), None, "{not_an_id}");
        }
        assert_eq!(split_identifier("PLAT-7"), Some(("PLAT", 7)));
    }

    #[test]
    fn parses_linear_issue_nodes() {
        let linear = json!({
            "data": {
                "issues": {
                    "nodes": [
                        {
                            "id": "uuid-1",
                            "identifier": "ENG-9",
                            "title": "GraphQL",
                            "state": {"name": "In Progress"},
                            "url": "https://linear.app/acme/issue/ENG-9",
                            "labels": {"nodes": [{"name": "backend"}, {"name": ""}, null]},
                            "assignee": {"name": "Ada"},
                            "creator": {"name": "Grace"},
                            "updatedAt": "2026-12-19T10:00:00Z"
                        },
                        {"id": "uuid-2", "title": "No identifier", "state": null, "labels": null, "assignee": null},
                        null
                    ]
                }
            }
        });
        let issues = parse_issues(linear);
        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0].id, "ENG-9");
        assert_eq!(issues[0].state, "In Progress");
        assert_eq!(issues[0].labels, vec!["backend".to_string()]);
        assert_eq!(issues[0].assignee, "Ada");
        assert_eq!(issues[0].author, "Grace");
        assert_eq!(issues[0].updated_at, "2026-12-19T10:00:00Z");
        assert_eq!(issues[0].source, "linear");
        assert_eq!(issues[1].id, "uuid-2");
        assert_eq!(issues[1].state, "");
        assert!(issues[1].labels.is_empty());
        assert!(parse_issues(json!({"data": null})).is_empty());
        assert!(parse_issues(json!({"data": {"issues": {"nodes": {}}}})).is_empty());
    }

    #[test]
    fn parses_linear_error_messages() {
        let value =
            json!({"errors": [{"message": "bad token"}, {"message": " "}, {"message": "again"}]});
        assert_eq!(error_message(&value).as_deref(), Some("bad token; again"));
        assert_eq!(error_message(&json!({})), None);
        assert_eq!(error_message(&json!({"errors": []})), None);
        assert_eq!(error_message(&json!({"errors": "x"})), None);
    }

    #[test]
    fn create_result_requires_success_and_an_issue() {
        let ok = created_from(
            "Mine",
            json!({"success": true, "issue": {"id": "u", "identifier": "ENG-1", "title": "", "url": "https://l/x"}}),
        );
        assert_eq!(
            ok,
            Ok(CreatedItem {
                id: "ENG-1".into(),
                title: "Mine".into(),
                url: "https://l/x".into()
            })
        );
        let renamed = created_from(
            "Mine",
            json!({"success": true, "issue": {"id": "u", "title": "Server"}}),
        );
        assert_eq!(
            renamed.map(|item| (item.id, item.title)),
            Ok(("u".into(), "Server".into()))
        );
        for bad in [
            json!({"success": false, "issue": {"id": "u"}}),
            json!({"success": true}),
            json!({"success": true, "issue": "nope"}),
            json!(null),
        ] {
            assert_eq!(
                created_from("t", bad),
                Err("Linear issueCreate did not return an issue"
                    .to_owned()
                    .into())
            );
        }
    }

    #[test]
    fn create_validates_input_before_touching_the_environment() {
        assert_eq!(
            linear_create_issue(" ", "", "team"),
            Err("issue title is required".to_owned())
        );
        assert_eq!(
            linear_create_issue("t", "", " "),
            Err("team id is required".to_owned())
        );
    }
}
