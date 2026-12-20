//! Jira Cloud REST v3.

use serde::Deserialize;
use serde_json::{Value, json};

use super::json::{lenient, names, object, objects_at, strings, text};
use super::net::{self, env_nonempty, is_success, nonempty};
use super::{CreatedItem, IssueItem, clamp_limit, or_else_empty};
use crate::codec::{base64_encode, percent_encode};
use crate::error::{IntegrationsError, ResultExt};

struct JiraConfig {
    base_url: String,
    email: String,
    token: String,
}

impl JiraConfig {
    fn from_parts(
        base_url: Option<&str>,
        email: Option<&str>,
        token: Option<&str>,
    ) -> Option<Self> {
        let base_url = nonempty(base_url)?.trim_end_matches('/').to_owned();
        if base_problem(&base_url).is_some() {
            return None;
        }
        Some(Self {
            base_url,
            email: nonempty(email)?,
            token: nonempty(token)?,
        })
    }

    fn from_env() -> Option<Self> {
        let token = env_nonempty("JIRA_API_TOKEN").or_else(|| env_nonempty("JIRA_TOKEN"));
        Self::from_parts(
            env_nonempty("JIRA_BASE_URL").as_deref(),
            env_nonempty("JIRA_EMAIL").as_deref(),
            token.as_deref(),
        )
        .or_else(Self::from_account)
    }

    /// The selected Jira account of Settings > Integrations (email plus API token).
    fn from_account() -> Option<Self> {
        let cred = crate::accounts::credential(crate::accounts::Provider::Jira, "")?;
        Self::from_parts(
            Some(&cred.account.base_url),
            Some(&cred.account.user),
            Some(&cred.secret),
        )
    }

    fn required() -> Result<Self, IntegrationsError> {
        if let Some(problem) = env_nonempty("JIRA_BASE_URL").and_then(|base| base_problem(&base)) {
            return Err(IntegrationsError::Config(problem));
        }
        Self::from_env().ok_or_else(|| {
            IntegrationsError::Config(
                "Jira is not configured: connect it under Settings > Integrations, or set JIRA_BASE_URL, JIRA_EMAIL, and JIRA_API_TOKEN (or JIRA_TOKEN)"
                    .to_owned(),
            )
        })
    }

    fn auth_header(&self) -> String {
        format!(
            "Basic {}",
            base64_encode(format!("{}:{}", self.email, self.token).as_bytes())
        )
    }
}

/// Why the Jira base URL may not carry the account's API token, if it may not.
fn base_problem(base_url: &str) -> Option<String> {
    if lumen_common::url_policy::insecure_allowed()
        && base_url.trim().to_ascii_lowercase().starts_with("http://")
    {
        return None;
    }
    lumen_common::url_policy::transport_problem(base_url, "JIRA_BASE_URL")
}

fn browse_url(base_url: &str, key: &str) -> String {
    format!("{base_url}/browse/{}", percent_encode(key))
}

/// Whether Jira credentials are present in the environment.
pub fn jira_configured() -> bool {
    JiraConfig::from_env().is_some()
}

fn error_message(text: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        let messages = value
            .get("errorMessages")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut parts = names(messages, "");
        if let Some(errors) = value.get("errors").and_then(Value::as_object) {
            parts.extend(errors.iter().filter_map(|(field, message)| {
                let message = message.as_str()?.trim();
                (!message.is_empty()).then(|| format!("{field}: {message}"))
            }));
        }
        if !parts.is_empty() {
            return parts.join("; ");
        }
        if let Some(message) = value.get("message").and_then(Value::as_str).map(str::trim)
            && !message.is_empty()
        {
            return message.to_owned();
        }
    }
    lumen_core::textutil::truncate_with(text.trim(), super::ERROR_TEXT_CHARS, "…")
}

/// Authenticated GET; the status and body are returned for any status.
fn get(config: &JiraConfig, path_and_query: &str) -> Result<(u16, String), IntegrationsError> {
    net::finish(
        "Jira",
        net::agent()
            .get(&format!("{}{path_and_query}", config.base_url))
            .header("Authorization", &config.auth_header())
            .header("Accept", "application/json")
            .call(),
    )
}

/// Authenticated JSON POST; the status and body are returned for any status.
fn post(
    config: &JiraConfig,
    path: &str,
    payload: &Value,
) -> Result<(u16, String), IntegrationsError> {
    net::finish(
        "Jira",
        net::agent()
            .post(&format!("{}{path}", config.base_url))
            .header("Authorization", &config.auth_header())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send_json(payload),
    )
}

/// A 2xx body parsed as JSON; other statuses become the Jira error text.
fn json_body((status, text): (u16, String)) -> Result<Value, IntegrationsError> {
    if !is_success(status) {
        return Err(IntegrationsError::Http(format!(
            "Jira HTTP {status}: {}",
            error_message(&text)
        )));
    }
    serde_json::from_str(&text).ctx("invalid Jira JSON response")
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Named {
    #[serde(deserialize_with = "text")]
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Person {
    #[serde(rename = "displayName", deserialize_with = "text")]
    display_name: String,
    #[serde(rename = "emailAddress", deserialize_with = "text")]
    email: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Fields {
    #[serde(deserialize_with = "text")]
    summary: String,
    #[serde(deserialize_with = "object")]
    status: Named,
    #[serde(deserialize_with = "lenient")]
    labels: Vec<Value>,
    #[serde(deserialize_with = "object")]
    assignee: Person,
    #[serde(deserialize_with = "object")]
    reporter: Person,
    #[serde(deserialize_with = "text")]
    updated: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Issue {
    #[serde(deserialize_with = "text")]
    key: String,
    #[serde(deserialize_with = "text")]
    id: String,
    #[serde(deserialize_with = "object")]
    fields: Fields,
}

fn parse_issues(base_url: &str, mut value: Value) -> Vec<IssueItem> {
    objects_at::<Issue>(&mut value, "/issues")
        .into_iter()
        .map(|issue| IssueItem {
            url: if issue.key.is_empty() {
                String::new()
            } else {
                browse_url(base_url, &issue.key)
            },
            id: or_else_empty(issue.key, issue.id),
            title: issue.fields.summary,
            state: issue.fields.status.name,
            labels: strings(&issue.fields.labels),
            assignee: or_else_empty(
                issue.fields.assignee.display_name.clone(),
                issue.fields.assignee.email.clone(),
            ),
            author: or_else_empty(
                issue.fields.reporter.display_name,
                issue.fields.reporter.email,
            ),
            updated_at: issue.fields.updated,
            source: "jira".to_owned(),
            ..IssueItem::default()
        })
        .collect()
}

/// Query used when the caller gives none: Jira Cloud's current search endpoint rejects a query
/// that has no restriction ("Unbounded JQL queries are not allowed"), so "recent issues" must be
/// spelled out.
const RECENT_ISSUES_JQL: &str = "created >= -30d ORDER BY created DESC";

/// Search Jira issues with a JQL query (or list recent issues when empty).
pub fn jira_issues(query: &str, limit: usize) -> Result<Vec<IssueItem>, String> {
    let config = JiraConfig::required()?;
    search_issues(&config, query, limit).map_err(String::from)
}

fn search_issues(
    config: &JiraConfig,
    query: &str,
    limit: usize,
) -> Result<Vec<IssueItem>, IntegrationsError> {
    let jql = match query.trim() {
        "" => RECENT_ISSUES_JQL,
        jql => jql,
    };
    let query_string = format!(
        "jql={}&maxResults={}&fields=summary,status,labels,assignee,reporter,updated",
        percent_encode(jql),
        clamp_limit(limit)
    );
    let mut response = get(config, &format!("/rest/api/3/search?{query_string}"))?;
    if response.0 == 410 {
        // Jira Cloud retired the legacy search endpoint; retry the new one.
        response = get(config, &format!("/rest/api/3/search/jql?{query_string}"))?;
    }
    Ok(parse_issues(&config.base_url, json_body(response)?))
}

/// Atlassian Document Format body with one paragraph per line.
fn adf_document(text: &str) -> Value {
    let paragraphs: Vec<Value> = text
        .split('\n')
        .map(|line| line.trim_end_matches('\r'))
        .map(|line| {
            if line.is_empty() {
                json!({ "type": "paragraph" })
            } else {
                json!({ "type": "paragraph", "content": [{ "type": "text", "text": line }] })
            }
        })
        .collect();
    json!({ "type": "doc", "version": 1, "content": paragraphs })
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Created {
    #[serde(deserialize_with = "text")]
    key: String,
    #[serde(deserialize_with = "text")]
    id: String,
    #[serde(rename = "self", deserialize_with = "text")]
    self_url: String,
}

/// Create a Jira issue in `project_key`.
pub fn jira_create_issue(
    project_key: &str,
    summary: &str,
    description: &str,
    issue_type: &str,
) -> Result<CreatedItem, String> {
    let config = JiraConfig::required()?;
    let project_key = project_key.trim();
    if project_key.is_empty() {
        return Err("project key is required".to_owned());
    }
    if summary.trim().is_empty() {
        return Err("issue summary is required".to_owned());
    }
    let issue_type = match issue_type.trim() {
        "" => "Task",
        name => name,
    };
    let mut fields = json!({
        "project": { "key": project_key },
        "summary": summary,
        "issuetype": { "name": issue_type }
    });
    if !description.trim().is_empty() {
        fields["description"] = adf_document(description);
    }
    let response = post(&config, "/rest/api/3/issue", &json!({ "fields": fields }))?;
    let created: Created = serde_json::from_value(json_body(response)?).unwrap_or_default();
    Ok(CreatedItem {
        url: if created.key.is_empty() {
            created.self_url
        } else {
            browse_url(&config.base_url, &created.key)
        },
        id: or_else_empty(created.key, created.id),
        title: summary.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_requires_all_three_parts_and_normalises_the_base_url() {
        assert!(JiraConfig::from_parts(None, None, None).is_none());
        assert!(JiraConfig::from_parts(Some("https://x"), None, Some("t")).is_none());
        assert!(JiraConfig::from_parts(Some(" "), Some("e"), Some("t")).is_none());
        assert!(JiraConfig::from_parts(Some("https://x"), Some("e"), Some("")).is_none());
        let config = JiraConfig::from_parts(
            Some(" https://x.atlassian.net// "),
            Some("dev@example.com"),
            Some("tok"),
        );
        let Some(config) = config else {
            panic!("complete config");
        };
        assert_eq!(config.base_url, "https://x.atlassian.net");
        assert_eq!(config.auth_header(), "Basic ZGV2QGV4YW1wbGUuY29tOnRvaw==");
        assert_eq!(
            browse_url(&config.base_url, "OPS 4"),
            "https://x.atlassian.net/browse/OPS%204"
        );
    }

    #[test]
    fn a_plain_http_base_to_another_host_never_gets_the_api_token() {
        let problem = base_problem("http://jira.corp:8080").unwrap_or_default();
        assert!(
            problem.contains("JIRA_BASE_URL") && problem.contains("LUMEN_ALLOW_INSECURE_HTTP"),
            "{problem}"
        );
        assert!(JiraConfig::from_parts(Some("http://jira.corp"), Some("e"), Some("t")).is_none());
        // Loopback (the test stubs, a local tunnel) is fine.
        assert!(
            JiraConfig::from_parts(Some("http://127.0.0.1:9000"), Some("e"), Some("t")).is_some()
        );
        assert!(JiraConfig::from_parts(Some("https://jira.corp"), Some("e"), Some("t")).is_some());
    }

    /// Serve `replies` (status, body) one per connection on a loopback port and return the base
    /// URL plus a handle yielding the request lines seen.
    fn stub(replies: Vec<(u16, &'static str)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let base = format!("http://{}", listener.local_addr().expect("stub addr"));
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (status, body) in replies {
                let Ok((stream, _)) = listener.accept() else {
                    break;
                };
                let mut reader = BufReader::new(stream);
                let mut request = String::new();
                let _ = reader.read_line(&mut request);
                seen.push(request.trim().to_owned());
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let mut stream = reader.into_inner();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
            seen
        });
        (base, handle)
    }

    #[test]
    fn an_empty_search_is_bounded_and_falls_back_to_the_new_endpoint() {
        let (base, seen) = stub(vec![
            (410, r#"{"errorMessages":["gone"]}"#),
            (
                200,
                r#"{"issues":[{"key":"OPS-4","fields":{"summary":"Fix it","status":{"name":"To Do"}}}]}"#,
            ),
        ]);
        let config = JiraConfig::from_parts(Some(&base), Some("e@x.test"), Some("tok"))
            .expect("complete config");
        let issues = search_issues(&config, "  ", 5).expect("search succeeds");
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].id, "OPS-4");
        assert_eq!(issues[0].title, "Fix it");
        let requests = seen.join().expect("stub thread");
        assert!(
            requests[0].starts_with("GET /rest/api/3/search?"),
            "{requests:?}"
        );
        assert!(
            requests[1].starts_with("GET /rest/api/3/search/jql?"),
            "{requests:?}"
        );
        for request in &requests {
            assert!(
                request.contains("jql=created%20%3E%3D%20-30d"),
                "an empty search must still carry a restriction: {request}"
            );
            assert!(request.contains("maxResults=5"), "{request}");
        }
    }

    #[test]
    fn a_given_query_is_sent_as_is_and_errors_carry_jiras_message() {
        let (base, seen) = stub(vec![(400, r#"{"errorMessages":["bad jql"]}"#)]);
        let config = JiraConfig::from_parts(Some(&base), Some("e@x.test"), Some("tok"))
            .expect("complete config");
        let err = search_issues(&config, "project = OPS", 3).expect_err("400 is an error");
        assert_eq!(err.to_string(), "Jira HTTP 400: bad jql");
        let requests = seen.join().expect("stub thread");
        assert!(
            requests[0].contains("jql=project%20%3D%20OPS"),
            "{requests:?}"
        );
    }

    #[test]
    fn parses_jira_issue_payloads() {
        let jira = json!({
            "issues": [
                {
                    "id": "10001",
                    "key": "OPS-4",
                    "fields": {
                        "summary": "Rotate keys",
                        "status": {"name": "To Do"},
                        "labels": ["security", "", null],
                        "assignee": {"displayName": "Grace"},
                        "reporter": {"displayName": "Ada"},
                        "updated": "2026-12-19T10:00:00.000+0000"
                    }
                },
                {
                    "id": "10002",
                    "fields": {
                        "summary": "No key",
                        "status": null,
                        "labels": null,
                        "assignee": {"emailAddress": "x@example.com"}
                    }
                },
                {}
            ]
        });
        let issues = parse_issues("https://jira.example.com", jira);
        assert_eq!(issues.len(), 3);
        assert_eq!(issues[0].id, "OPS-4");
        assert_eq!(issues[0].url, "https://jira.example.com/browse/OPS-4");
        assert_eq!(issues[0].labels, vec!["security".to_string()]);
        assert_eq!(issues[0].assignee, "Grace");
        assert_eq!(issues[0].author, "Ada");
        assert_eq!(issues[0].updated_at, "2026-12-19T10:00:00.000+0000");
        assert_eq!(issues[0].source, "jira");
        assert_eq!(issues[1].id, "10002");
        assert_eq!(issues[1].url, "");
        assert_eq!(issues[1].assignee, "x@example.com");
        assert!(parse_issues("https://j", json!({"issues": "x"})).is_empty());
    }

    #[test]
    fn jira_error_message_extracts_messages_and_field_errors() {
        let text = r#"{"errorMessages":["Bad JQL"],"errors":{"summary":"required"}}"#;
        assert_eq!(error_message(text), "Bad JQL; summary: required");
        assert_eq!(error_message("plain failure"), "plain failure");
        assert_eq!(error_message(r#"{"message":" nope "}"#), "nope");
        assert_eq!(
            error_message(r#"{"errorMessages":[" "]}"#),
            r#"{"errorMessages":[" "]}"#
        );
        let long = "x".repeat(500);
        assert!(error_message(&long).chars().count() <= 301);
    }

    #[test]
    fn json_body_maps_statuses_and_bad_json() {
        assert_eq!(json_body((200, "{\"a\":1}".into())), Ok(json!({"a": 1})));
        assert_eq!(
            json_body((400, r#"{"errorMessages":["Bad"]}"#.into()))
                .unwrap_err()
                .to_string(),
            "Jira HTTP 400: Bad"
        );
        let err = json_body((200, "<html>".into()))
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert!(err.starts_with("invalid Jira JSON response: "), "{err}");
    }

    #[test]
    fn adf_document_has_paragraphs_per_line() {
        let doc = adf_document("first\n\nsecond\r\n");
        assert_eq!(doc.get("type").and_then(Value::as_str), Some("doc"));
        let paragraphs = doc
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        assert_eq!(paragraphs, 4);
        assert_eq!(
            doc.pointer("/content/0/content/0/text")
                .and_then(Value::as_str),
            Some("first")
        );
        assert!(doc.pointer("/content/1/content").is_none());
        assert_eq!(
            doc.pointer("/content/2/content/0/text")
                .and_then(Value::as_str),
            Some("second")
        );
    }
}
