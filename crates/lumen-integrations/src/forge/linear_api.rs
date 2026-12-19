//! Linear GraphQL client for the Integrations pane and the issue page: identity and workspace,
//! teams with states, labels and members, full issue detail, updates and comments. API keys go in the
//! `Authorization` header as is; OAuth access tokens as `Bearer`.

use serde_json::{Value, json};

use super::hosted::{now, str_at};
use crate::error::IntegrationsError;
use crate::rest::{Call, FailureKind, RateLimit, Reply, classify, error_detail};

/// Production endpoint.
const ENDPOINT: &str = "https://api.linear.app/graphql";

/// Who the token belongs to and which workspace it opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinearIdentity {
    /// User display name.
    pub user: String,
    /// User email.
    pub email: String,
    /// Workspace id.
    pub workspace_id: String,
    /// Workspace URL key (`acme` in `linear.app/acme`).
    pub workspace_key: String,
    /// Workspace name.
    pub workspace_name: String,
    /// Rate-limit figures from the answer.
    pub rate_limit: Option<RateLimit>,
}

/// A workflow state of a team.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinearState {
    /// State id (for updates).
    pub id: String,
    /// Name (`In Progress`).
    pub name: String,
    /// `triage`, `backlog`, `unstarted`, `started`, `completed` or `canceled`.
    pub kind: String,
    /// Sort position.
    pub position: f64,
}

/// A team with the lookups its issue forms need.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinearTeam {
    /// Team id.
    pub id: String,
    /// Key (`ENG`).
    pub key: String,
    /// Name.
    pub name: String,
    /// Workflow states, in board order.
    pub states: Vec<LinearState>,
    /// Labels as `(id, name)`.
    pub labels: Vec<(String, String)>,
    /// Members as `(id, name)`.
    pub members: Vec<(String, String)>,
}

/// One comment on an issue.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinearComment {
    /// Author name.
    pub author: String,
    /// Markdown body.
    pub body: String,
    /// ISO-8601 creation time.
    pub created_at: String,
}

/// An issue with its richer fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinearIssue {
    /// Issue id (UUID).
    pub id: String,
    /// `ENG-12`.
    pub identifier: String,
    /// Title.
    pub title: String,
    /// Markdown description.
    pub description: String,
    /// Web URL.
    pub url: String,
    /// 0 none, 1 urgent, 2 high, 3 medium, 4 low.
    pub priority: u8,
    /// `Urgent`, `High`, ...
    pub priority_label: String,
    /// Estimate points.
    pub estimate: Option<f64>,
    /// Due date (`YYYY-MM-DD`).
    pub due_date: String,
    /// State name.
    pub state: String,
    /// State type.
    pub state_kind: String,
    /// Assignee name.
    pub assignee: String,
    /// Creator name.
    pub creator: String,
    /// Label names.
    pub labels: Vec<String>,
    /// Project name.
    pub project: String,
    /// Cycle number.
    pub cycle: Option<u64>,
    /// Parent issue identifier.
    pub parent: String,
    /// Team key.
    pub team: String,
    /// Creation and update times.
    pub created_at: String,
    /// Update time.
    pub updated_at: String,
    /// Comments, oldest first.
    pub comments: Vec<LinearComment>,
}

/// Fields to change on an issue; `None` leaves a field alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinearUpdate {
    /// New title.
    pub title: Option<String>,
    /// New markdown description.
    pub description: Option<String>,
    /// Workflow state id.
    pub state_id: Option<String>,
    /// Assignee user id; `Some("")` unassigns.
    pub assignee_id: Option<String>,
    /// Priority 0..=4.
    pub priority: Option<u8>,
    /// Replace the label set with these ids.
    pub label_ids: Option<Vec<String>>,
    /// Project id.
    pub project_id: Option<String>,
    /// Due date `YYYY-MM-DD`; `Some("")` clears.
    pub due_date: Option<String>,
    /// Estimate points.
    pub estimate: Option<f64>,
}

impl LinearUpdate {
    fn input(&self) -> Value {
        let mut input = serde_json::Map::new();
        let mut put = |key: &str, value: Value| {
            input.insert(key.to_owned(), value);
        };
        if let Some(v) = &self.title {
            put("title", json!(v));
        }
        if let Some(v) = &self.description {
            put("description", json!(v));
        }
        if let Some(v) = &self.state_id {
            put("stateId", json!(v));
        }
        if let Some(v) = &self.assignee_id {
            put(
                "assigneeId",
                if v.is_empty() { Value::Null } else { json!(v) },
            );
        }
        if let Some(v) = self.priority {
            put("priority", json!(v));
        }
        if let Some(v) = &self.label_ids {
            put("labelIds", json!(v));
        }
        if let Some(v) = &self.project_id {
            put("projectId", json!(v));
        }
        if let Some(v) = &self.due_date {
            put("dueDate", if v.is_empty() { Value::Null } else { json!(v) });
        }
        if let Some(v) = self.estimate {
            put("estimate", json!(v));
        }
        Value::Object(input)
    }
}

const VIEWER: &str = "query { viewer { id name email organization { id urlKey name } } }";
const TEAMS: &str = "query { teams(first: 50) { nodes { id key name states { nodes { id name type position } } labels(first: 100) { nodes { id name } } members(first: 100) { nodes { id name } } } } }";
const ISSUE: &str = "query Issue($id: String!) { issue(id: $id) { id identifier title description url priority priorityLabel estimate dueDate createdAt updatedAt state { name type } assignee { name } creator { name } labels { nodes { name } } project { name } cycle { number } parent { identifier } team { key } comments(first: 50) { nodes { body createdAt user { name } } } } }";
const UPDATE: &str = "mutation Update($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success issue { identifier } } }";
const COMMENT: &str = "mutation Comment($id: String!, $body: String!) { commentCreate(input: { issueId: $id, body: $body }) { success } }";

/// A Linear client bound to one token.
#[derive(Debug)]
pub struct LinearClient {
    endpoint: String,
    authorization: String,
}

impl LinearClient {
    /// Client for the production API. `oauth` marks an OAuth access token (sent as `Bearer`).
    #[must_use]
    pub fn new(secret: &str, oauth: bool) -> Self {
        Self::with_endpoint(ENDPOINT, secret, oauth)
    }

    /// Client for an explicit endpoint (tests, proxies).
    #[must_use]
    pub fn with_endpoint(endpoint: &str, secret: &str, oauth: bool) -> Self {
        Self {
            endpoint: endpoint.to_owned(),
            authorization: if oauth {
                format!("Bearer {secret}")
            } else {
                secret.to_owned()
            },
        }
    }

    fn run(
        &self,
        query: &str,
        variables: Value,
    ) -> Result<(Value, Option<RateLimit>), IntegrationsError> {
        let reply = Call::new("POST", &self.endpoint)
            .header("Authorization", &self.authorization)
            .json(&json!({"query": query, "variables": variables}))
            .send()?;
        let limit = reply.rate_limit();
        let body = reply.json().unwrap_or(Value::Null);
        let ratelimited = body
            .pointer("/errors/0/extensions/code")
            .and_then(Value::as_str)
            == Some("RATELIMITED");
        if ratelimited {
            let retry = limit.as_ref().and_then(|l| {
                l.retry_after
                    .or_else(|| l.reset_at.map(|at| at.saturating_sub(now())))
            });
            return Err(IntegrationsError::Http(
                FailureKind::RateLimited { retry_after: retry }.message("Linear", ""),
            ));
        }
        if !reply.ok() {
            return Err(failure(&reply));
        }
        if let Some(message) = body.pointer("/errors/0/message").and_then(Value::as_str) {
            return Err(IntegrationsError::Http(format!(
                "Linear API error: {message}"
            )));
        }
        Ok((body, limit))
    }

    /// Verify the token and read the workspace it opens.
    ///
    /// # Errors
    /// The token was rejected or Linear was unreachable.
    pub fn verify(&self) -> Result<LinearIdentity, IntegrationsError> {
        let (body, rate_limit) = self.run(VIEWER, Value::Null)?;
        let viewer = body.pointer("/data/viewer").cloned().unwrap_or(Value::Null);
        if viewer.is_null() {
            return Err(IntegrationsError::Protocol(
                "Linear returned no viewer".into(),
            ));
        }
        Ok(LinearIdentity {
            user: str_at(&viewer, "/name"),
            email: str_at(&viewer, "/email"),
            workspace_id: str_at(&viewer, "/organization/id"),
            workspace_key: str_at(&viewer, "/organization/urlKey"),
            workspace_name: str_at(&viewer, "/organization/name"),
            rate_limit,
        })
    }

    /// Teams with their states, labels and members.
    ///
    /// # Errors
    /// The request failed.
    pub fn teams(&self) -> Result<Vec<LinearTeam>, IntegrationsError> {
        let (body, _) = self.run(TEAMS, Value::Null)?;
        let nodes = body
            .pointer("/data/teams/nodes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(nodes
            .iter()
            .map(|team| {
                let list = |pointer: &str| -> Vec<Value> {
                    team.pointer(pointer)
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                };
                let mut states: Vec<LinearState> = list("/states/nodes")
                    .iter()
                    .map(|s| LinearState {
                        id: str_at(s, "/id"),
                        name: str_at(s, "/name"),
                        kind: str_at(s, "/type"),
                        position: s.get("position").and_then(Value::as_f64).unwrap_or(0.0),
                    })
                    .collect();
                states.sort_by(|a, b| a.position.total_cmp(&b.position));
                let pairs = |pointer: &str| -> Vec<(String, String)> {
                    list(pointer)
                        .iter()
                        .map(|n| (str_at(n, "/id"), str_at(n, "/name")))
                        .collect()
                };
                LinearTeam {
                    id: str_at(team, "/id"),
                    key: str_at(team, "/key"),
                    name: str_at(team, "/name"),
                    states,
                    labels: pairs("/labels/nodes"),
                    members: pairs("/members/nodes"),
                }
            })
            .collect())
    }

    /// One issue by identifier (`ENG-12`) or id.
    ///
    /// # Errors
    /// The request failed or the issue does not exist.
    pub fn issue(&self, identifier: &str) -> Result<LinearIssue, IntegrationsError> {
        let (body, _) = self.run(ISSUE, json!({"id": identifier}))?;
        let issue = body
            .pointer("/data/issue")
            .filter(|v| !v.is_null())
            .ok_or_else(|| {
                IntegrationsError::Http(format!("Linear could not find {identifier}"))
            })?;
        let names = |pointer: &str| -> Vec<String> {
            issue
                .pointer(pointer)
                .and_then(Value::as_array)
                .map(|nodes| nodes.iter().map(|n| str_at(n, "/name")).collect())
                .unwrap_or_default()
        };
        let mut comments: Vec<LinearComment> = issue
            .pointer("/comments/nodes")
            .and_then(Value::as_array)
            .map(|nodes| {
                nodes
                    .iter()
                    .map(|c| LinearComment {
                        author: str_at(c, "/user/name"),
                        body: str_at(c, "/body"),
                        created_at: str_at(c, "/createdAt"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        comments.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        Ok(LinearIssue {
            id: str_at(issue, "/id"),
            identifier: str_at(issue, "/identifier"),
            title: str_at(issue, "/title"),
            description: str_at(issue, "/description"),
            url: str_at(issue, "/url"),
            priority: issue
                .get("priority")
                .and_then(Value::as_u64)
                .and_then(|p| u8::try_from(p).ok())
                .unwrap_or(0),
            priority_label: str_at(issue, "/priorityLabel"),
            estimate: issue.get("estimate").and_then(Value::as_f64),
            due_date: str_at(issue, "/dueDate"),
            state: str_at(issue, "/state/name"),
            state_kind: str_at(issue, "/state/type"),
            assignee: str_at(issue, "/assignee/name"),
            creator: str_at(issue, "/creator/name"),
            labels: names("/labels/nodes"),
            project: str_at(issue, "/project/name"),
            cycle: issue.pointer("/cycle/number").and_then(Value::as_u64),
            parent: str_at(issue, "/parent/identifier"),
            team: str_at(issue, "/team/key"),
            created_at: str_at(issue, "/createdAt"),
            updated_at: str_at(issue, "/updatedAt"),
            comments,
        })
    }

    /// Apply `update` to the issue `id` (UUID or identifier).
    ///
    /// # Errors
    /// The request failed or Linear refused the change.
    pub fn update(&self, id: &str, update: &LinearUpdate) -> Result<(), IntegrationsError> {
        let (body, _) = self.run(UPDATE, json!({"id": id, "input": update.input()}))?;
        if body
            .pointer("/data/issueUpdate/success")
            .and_then(Value::as_bool)
            == Some(true)
        {
            Ok(())
        } else {
            Err(IntegrationsError::Http(
                "Linear did not apply the update".into(),
            ))
        }
    }

    /// Add a markdown comment to issue `id`.
    ///
    /// # Errors
    /// The request failed or Linear refused the comment.
    pub fn comment(&self, id: &str, body: &str) -> Result<(), IntegrationsError> {
        let (reply, _) = self.run(COMMENT, json!({"id": id, "body": body}))?;
        if reply
            .pointer("/data/commentCreate/success")
            .and_then(Value::as_bool)
            == Some(true)
        {
            Ok(())
        } else {
            Err(IntegrationsError::Http(
                "Linear did not add the comment".into(),
            ))
        }
    }
}

fn failure(reply: &Reply) -> IntegrationsError {
    let kind = classify(reply, now());
    IntegrationsError::Http(kind.message("Linear", &error_detail(&reply.body)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{Fake, Resp, Route};

    fn client(fake: &Fake, oauth: bool) -> LinearClient {
        LinearClient::with_endpoint(&format!("{}/graphql", fake.base), "lin_api_key", oauth)
    }

    #[test]
    fn verify_reads_viewer_and_workspace_with_rate_limit_headers() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![Resp::json(
                200,
                r#"{"data":{"viewer":{"id":"u1","name":"Ada","email":"ada@acme.test","organization":{"id":"o1","urlKey":"acme","name":"Acme Inc"}}}}"#,
            )
            .with("X-RateLimit-Requests-Limit", "5000")
            .with("X-RateLimit-Requests-Remaining", "4998")
            .with("X-RateLimit-Requests-Reset", "1700003600000")],
        )]);
        let who = client(&fake, false).verify().unwrap();
        assert_eq!(
            (who.user.as_str(), who.workspace_key.as_str()),
            ("Ada", "acme")
        );
        let limit = who.rate_limit.unwrap();
        assert_eq!(
            (limit.limit, limit.remaining, limit.reset_at),
            (Some(5000), Some(4998), Some(1_700_003_600))
        );
        assert_eq!(fake.seen()[0].header("authorization"), Some("lin_api_key"));
        let _ = client(&fake, true).verify();
        assert_eq!(
            fake.seen()[1].header("authorization"),
            Some("Bearer lin_api_key")
        );
    }

    #[test]
    fn a_ratelimited_error_code_becomes_rate_limit_copy() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![Resp::json(400, r#"{"errors":[{"message":"Rate limit exceeded","extensions":{"code":"RATELIMITED"}}]}"#)
                .with("Retry-After", "45")],
        )]);
        let err = client(&fake, false).verify().unwrap_err();
        assert!(
            err.to_string()
                .contains("rate limit reached; retry in 45 s"),
            "{err}"
        );
    }

    #[test]
    fn auth_failures_and_graphql_errors_are_reported() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![
                Resp::json(401, r#"{"errors":[{"message":"Authentication required"}]}"#),
                Resp::json(200, r#"{"errors":[{"message":"Field x is invalid"}]}"#),
            ],
        )]);
        let c = client(&fake, false);
        assert!(
            c.verify()
                .unwrap_err()
                .to_string()
                .contains("rejected the token")
        );
        assert!(
            c.verify()
                .unwrap_err()
                .to_string()
                .contains("Field x is invalid")
        );
    }

    #[test]
    fn teams_carry_sorted_states_labels_and_members() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![Resp::json(
                200,
                r#"{"data":{"teams":{"nodes":[{"id":"t1","key":"ENG","name":"Engineering",
                "states":{"nodes":[{"id":"s2","name":"Done","type":"completed","position":2},{"id":"s1","name":"Todo","type":"unstarted","position":1}]},
                "labels":{"nodes":[{"id":"l1","name":"bug"}]},"members":{"nodes":[{"id":"m1","name":"Ada"}]}}]}}}"#,
            )],
        )]);
        let teams = client(&fake, false).teams().unwrap();
        assert_eq!(teams[0].key, "ENG");
        assert_eq!(teams[0].states[0].name, "Todo");
        assert_eq!(teams[0].labels, [("l1".to_owned(), "bug".to_owned())]);
        assert_eq!(teams[0].members[0].1, "Ada");
    }

    #[test]
    fn issue_detail_maps_the_richer_fields_and_orders_comments() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![Resp::json(
                200,
                r#"{"data":{"issue":{"id":"i1","identifier":"ENG-12","title":"Crash","description":"Steps\n1. x","url":"https://linear.app/acme/issue/ENG-12",
                "priority":2,"priorityLabel":"High","estimate":3,"dueDate":"2026-01-31","createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-02T00:00:00Z",
                "state":{"name":"In Progress","type":"started"},"assignee":{"name":"Ada"},"creator":{"name":"Bob"},
                "labels":{"nodes":[{"name":"bug"},{"name":"p1"}]},"project":{"name":"Q1"},"cycle":{"number":7},"parent":{"identifier":"ENG-1"},"team":{"key":"ENG"},
                "comments":{"nodes":[{"body":"later","createdAt":"2026-01-02T00:00:00Z","user":{"name":"Bob"}},{"body":"first","createdAt":"2026-01-01T12:00:00Z","user":{"name":"Ada"}}]}}}}"#,
            )],
        )]);
        let issue = client(&fake, false).issue("ENG-12").unwrap();
        assert_eq!(issue.priority, 2);
        assert_eq!(issue.estimate, Some(3.0));
        assert_eq!(issue.cycle, Some(7));
        assert_eq!(issue.labels, ["bug", "p1"]);
        assert_eq!(issue.comments[0].body, "first");
        assert_eq!(issue.parent, "ENG-1");
        let sent: Value = serde_json::from_str(&fake.seen()[0].body).unwrap();
        assert_eq!(sent["variables"]["id"], "ENG-12");
    }

    #[test]
    fn a_missing_issue_is_an_error_not_an_empty_issue() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![Resp::json(200, r#"{"data":{"issue":null}}"#)],
        )]);
        assert!(
            client(&fake, false)
                .issue("ENG-99")
                .unwrap_err()
                .to_string()
                .contains("could not find ENG-99")
        );
    }

    #[test]
    fn update_sends_only_the_changed_fields() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![Resp::json(
                200,
                r#"{"data":{"issueUpdate":{"success":true,"issue":{"identifier":"ENG-12"}}}}"#,
            )],
        )]);
        client(&fake, false)
            .update(
                "ENG-12",
                &LinearUpdate {
                    state_id: Some("s1".into()),
                    assignee_id: Some(String::new()),
                    priority: Some(1),
                    label_ids: Some(vec!["l1".into()]),
                    due_date: Some("2026-02-01".into()),
                    ..LinearUpdate::default()
                },
            )
            .unwrap();
        let sent: Value = serde_json::from_str(&fake.seen()[0].body).unwrap();
        let input = &sent["variables"]["input"];
        assert_eq!(input["stateId"], "s1");
        assert!(
            input["assigneeId"].is_null(),
            "an empty assignee id unassigns"
        );
        assert_eq!(input["priority"], 1);
        assert_eq!(input["labelIds"], json!(["l1"]));
        assert!(input.get("title").is_none() && input.get("estimate").is_none());
    }

    #[test]
    fn comments_report_failure_when_linear_says_no() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![
                Resp::json(200, r#"{"data":{"commentCreate":{"success":true}}}"#),
                Resp::json(200, r#"{"data":{"commentCreate":{"success":false}}}"#),
            ],
        )]);
        let c = client(&fake, false);
        assert!(c.comment("i1", "hello").is_ok());
        assert!(c.comment("i1", "hello").is_err());
    }
}
