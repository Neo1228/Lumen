//! Jira client for the Integrations pane and the issue page: credential verification with friendly
//! failures, Cloud gateway resolution, rich issue detail (ADF read), transitions, comments and ADF
//! writes. Cloud and Atlassian OAuth use REST v3 with ADF; Server/Data Center use v2 with plain text.

use serde_json::{Value, json};

use super::adf::{adf_to_text, text_to_adf};
use super::hosted::{basic_header, enc, now, str_at};
use crate::error::IntegrationsError;
use crate::rest::{Call, RateLimit, Reply, classify, error_detail};

/// How requests authenticate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JiraAuth {
    /// Cloud: email plus API token (HTTP Basic).
    Basic {
        /// Account email.
        email: String,
        /// API token.
        token: String,
    },
    /// Server/Data Center personal access token.
    Bearer(String),
}

/// Who the credential belongs to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JiraIdentity {
    /// Display name.
    pub display_name: String,
    /// Email, when visible.
    pub email: String,
    /// Account id (Cloud) or user name (Server).
    pub account_id: String,
    /// REST version that answered (`3` or `2`).
    pub api_version: u8,
    /// Base URL that answered (the site, or the Atlassian gateway).
    pub base_url: String,
    /// Rate-limit figures, when the host reports them.
    pub rate_limit: Option<RateLimit>,
}

/// A workflow transition available for an issue.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JiraTransition {
    /// Transition id.
    pub id: String,
    /// Action name (`Start progress`).
    pub name: String,
    /// Target status name.
    pub to: String,
}

/// One comment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JiraComment {
    /// Author display name.
    pub author: String,
    /// Body as Markdown-flavoured text.
    pub body: String,
    /// ISO-8601 creation time.
    pub created: String,
}

/// An issue with its richer fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JiraIssueDetail {
    /// Key (`OPS-12`).
    pub key: String,
    /// Summary line.
    pub summary: String,
    /// Description converted from ADF to text.
    pub description: String,
    /// Status name.
    pub status: String,
    /// Status category (`To Do`, `In Progress`, `Done`).
    pub status_category: String,
    /// Priority name.
    pub priority: String,
    /// Issue type name.
    pub issue_type: String,
    /// Assignee display name.
    pub assignee: String,
    /// Reporter display name.
    pub reporter: String,
    /// Labels.
    pub labels: Vec<String>,
    /// Component names.
    pub components: Vec<String>,
    /// Fix version names.
    pub fix_versions: Vec<String>,
    /// Parent issue key.
    pub parent: String,
    /// Due date.
    pub due: String,
    /// Creation time.
    pub created: String,
    /// Update time.
    pub updated: String,
    /// Browse URL.
    pub url: String,
}

/// A page of search results.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JiraPage {
    /// Matching issues (summary fields only).
    pub issues: Vec<JiraIssueDetail>,
    /// Token for the next page, when there is one.
    pub next_page_token: Option<String>,
}

/// Fields requested for detail and search.
const FIELDS: &str = "summary,description,status,priority,issuetype,assignee,reporter,labels,components,fixVersions,parent,duedate,created,updated";

/// A Jira client bound to one site and credential.
#[derive(Debug)]
pub struct JiraClient {
    site: String,
    base: String,
    auth: String,
    api: u8,
}

impl JiraClient {
    /// Client for `site` (`https://acme.atlassian.net`).
    #[must_use]
    pub fn new(site: &str, auth: &JiraAuth) -> Self {
        let site = site.trim().trim_end_matches('/').to_owned();
        Self {
            base: site.clone(),
            site,
            auth: match auth {
                JiraAuth::Basic { email, token } => basic_header(email, token),
                JiraAuth::Bearer(token) => format!("Bearer {token}"),
            },
            api: 3,
        }
    }

    fn get(&self, path: &str) -> Result<Reply, IntegrationsError> {
        Call::new("GET", format!("{}{path}", self.base))
            .header("Authorization", &self.auth)
            .send()
    }

    fn send(
        &self,
        method: &'static str,
        path: &str,
        body: &Value,
    ) -> Result<Reply, IntegrationsError> {
        Call::new(method, format!("{}{path}", self.base))
            .header("Authorization", &self.auth)
            .json(body)
            .send()
    }

    fn checked(&self, reply: Reply) -> Result<Reply, IntegrationsError> {
        if reply.ok() {
            return Ok(reply);
        }
        let detail = jira_detail(&reply.body);
        Err(IntegrationsError::Http(
            classify(&reply, now()).message("Jira", &detail),
        ))
    }

    fn rest(&self, tail: &str) -> String {
        format!("/rest/api/{}{tail}", self.api)
    }

    /// Resolve the Atlassian gateway base for `site` through `/_edge/tenant_info` (`gateway_root` is
    /// `https://api.atlassian.com` in production). Scoped API tokens and OAuth tokens need it.
    ///
    /// # Errors
    /// The site did not answer with a cloud id.
    pub fn gateway_base(site: &str, gateway_root: &str) -> Result<String, IntegrationsError> {
        let reply = Call::new(
            "GET",
            format!("{}/_edge/tenant_info", site.trim().trim_end_matches('/')),
        )
        .send()?;
        let cloud_id = reply
            .json()
            .ok()
            .map(|v| str_at(&v, "/cloudId"))
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                IntegrationsError::Protocol("the site did not report a cloud id".into())
            })?;
        Ok(format!(
            "{}/ex/jira/{cloud_id}",
            gateway_root.trim_end_matches('/')
        ))
    }

    /// Verify the credential with `GET /myself` (v3, then v2 for Server). Failures read as advice.
    ///
    /// # Errors
    /// Rejected credentials, a site that is not Jira, or an unreachable host.
    pub fn verify(&mut self) -> Result<JiraIdentity, IntegrationsError> {
        for api in [3u8, 2] {
            self.api = api;
            let reply = self.get(&self.rest("/myself"))?;
            match reply.status {
                200 => {
                    let Ok(body) = reply.json() else {
                        return Err(IntegrationsError::Http(format!(
                            "{} returned a web page instead of Jira JSON; check the site URL (for example https://yourcompany.atlassian.net)",
                            self.site
                        )));
                    };
                    return Ok(JiraIdentity {
                        display_name: str_at(&body, "/displayName"),
                        email: str_at(&body, "/emailAddress"),
                        account_id: [str_at(&body, "/accountId"), str_at(&body, "/name")]
                            .into_iter()
                            .find(|v| !v.is_empty())
                            .unwrap_or_default(),
                        api_version: api,
                        base_url: self.base.clone(),
                        rate_limit: reply.rate_limit(),
                    });
                }
                401 => {
                    return Err(IntegrationsError::Http(
                        "Jira rejected the credentials; check the email and API token (Server/Data Center: use a personal access token)".into(),
                    ));
                }
                403 => {
                    return Err(IntegrationsError::Http(
                        "Jira denied access; the account or token lacks permission (scoped tokens need the Atlassian gateway)".into(),
                    ));
                }
                404 => {}
                _ => {
                    return Err(self
                        .checked(reply)
                        .err()
                        .unwrap_or_else(|| IntegrationsError::Http("Jira request failed".into())));
                }
            }
        }
        Err(IntegrationsError::Http(format!(
            "{} does not look like a Jira site (no /rest/api/3/myself or /rest/api/2/myself)",
            self.site
        )))
    }

    /// Route requests through the Atlassian gateway at `base` (from [`JiraClient::gateway_base`]).
    pub fn use_gateway(&mut self, base: &str) {
        self.base = base.trim_end_matches('/').to_owned();
    }

    fn detail(&self, issue: &Value) -> JiraIssueDetail {
        let fields = issue.get("fields").cloned().unwrap_or(Value::Null);
        let names = |pointer: &str| -> Vec<String> {
            fields
                .pointer(pointer)
                .and_then(Value::as_array)
                .map(|items| items.iter().map(|i| str_at(i, "/name")).collect())
                .unwrap_or_default()
        };
        let description = match fields.get("description") {
            Some(Value::String(plain)) => plain.clone(),
            Some(doc @ Value::Object(_)) => adf_to_text(doc),
            _ => String::new(),
        };
        let key = str_at(issue, "/key");
        JiraIssueDetail {
            url: format!("{}/browse/{}", self.site, enc(&key)),
            key,
            summary: str_at(&fields, "/summary"),
            description,
            status: str_at(&fields, "/status/name"),
            status_category: str_at(&fields, "/status/statusCategory/name"),
            priority: str_at(&fields, "/priority/name"),
            issue_type: str_at(&fields, "/issuetype/name"),
            assignee: str_at(&fields, "/assignee/displayName"),
            reporter: str_at(&fields, "/reporter/displayName"),
            labels: fields
                .get("labels")
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            components: names("/components"),
            fix_versions: names("/fixVersions"),
            parent: str_at(&fields, "/parent/key"),
            due: str_at(&fields, "/duedate"),
            created: str_at(&fields, "/created"),
            updated: str_at(&fields, "/updated"),
        }
    }

    /// One issue with its richer fields.
    ///
    /// # Errors
    /// The request failed or the issue does not exist.
    pub fn issue(&self, key: &str) -> Result<JiraIssueDetail, IntegrationsError> {
        let reply =
            self.checked(self.get(&self.rest(&format!("/issue/{}?fields={FIELDS}", enc(key))))?)?;
        Ok(self.detail(&reply.json()?))
    }

    /// Search with JQL using the token-paged endpoint; pass the previous page's token for more.
    ///
    /// # Errors
    /// The request failed.
    pub fn search(
        &self,
        jql: &str,
        limit: usize,
        page_token: Option<&str>,
    ) -> Result<JiraPage, IntegrationsError> {
        let mut path = self.rest(&format!(
            "/search/jql?jql={}&maxResults={}&fields={FIELDS}",
            enc(jql),
            limit.clamp(1, 100)
        ));
        if let Some(token) = page_token {
            path.push_str(&format!("&nextPageToken={}", enc(token)));
        }
        let body = self.checked(self.get(&path)?)?.json()?;
        Ok(JiraPage {
            issues: body
                .get("issues")
                .and_then(Value::as_array)
                .map(|items| items.iter().map(|i| self.detail(i)).collect())
                .unwrap_or_default(),
            next_page_token: Some(str_at(&body, "/nextPageToken")).filter(|t| !t.is_empty()),
        })
    }

    /// Transitions the issue can take now.
    ///
    /// # Errors
    /// The request failed.
    pub fn transitions(&self, key: &str) -> Result<Vec<JiraTransition>, IntegrationsError> {
        let body = self
            .checked(self.get(&self.rest(&format!("/issue/{}/transitions", enc(key))))?)?
            .json()?;
        Ok(body
            .get("transitions")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|t| JiraTransition {
                        id: str_at(t, "/id"),
                        name: str_at(t, "/name"),
                        to: str_at(t, "/to/name"),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Move the issue through transition `id`.
    ///
    /// # Errors
    /// Jira refused the transition (for example required fields).
    pub fn transition(&self, key: &str, id: &str) -> Result<(), IntegrationsError> {
        self.checked(self.send(
            "POST",
            &self.rest(&format!("/issue/{}/transitions", enc(key))),
            &json!({"transition": {"id": id}}),
        )?)
        .map(|_| ())
    }

    /// Comments, oldest first.
    ///
    /// # Errors
    /// The request failed.
    pub fn comments(&self, key: &str) -> Result<Vec<JiraComment>, IntegrationsError> {
        let body = self
            .checked(
                self.get(&self.rest(&format!("/issue/{}/comment?orderBy=created", enc(key))))?,
            )?
            .json()?;
        Ok(body
            .get("comments")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|c| JiraComment {
                        author: str_at(c, "/author/displayName"),
                        body: match c.get("body") {
                            Some(Value::String(plain)) => plain.clone(),
                            Some(doc) => adf_to_text(doc),
                            None => String::new(),
                        },
                        created: str_at(c, "/created"),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn body_value(&self, markdown: &str) -> Value {
        if self.api >= 3 {
            text_to_adf(markdown)
        } else {
            Value::String(markdown.to_owned())
        }
    }

    /// Add a comment written in Markdown.
    ///
    /// # Errors
    /// The request failed.
    pub fn add_comment(&self, key: &str, markdown: &str) -> Result<(), IntegrationsError> {
        self.checked(self.send(
            "POST",
            &self.rest(&format!("/issue/{}/comment", enc(key))),
            &json!({"body": self.body_value(markdown)}),
        )?)
        .map(|_| ())
    }

    /// Replace the description with Markdown text.
    ///
    /// # Errors
    /// The request failed.
    pub fn set_description(&self, key: &str, markdown: &str) -> Result<(), IntegrationsError> {
        self.checked(self.send(
            "PUT",
            &self.rest(&format!("/issue/{}", enc(key))),
            &json!({"fields": {"description": self.body_value(markdown)}}),
        )?)
        .map(|_| ())
    }
}

fn jira_detail(body: &str) -> String {
    let detail = error_detail(body);
    if !detail.is_empty() {
        return detail;
    }
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.get("errors").and_then(Value::as_object).map(|m| {
                m.iter()
                    .map(|(k, v)| format!("{k}: {}", v.as_str().unwrap_or_default()))
                    .collect::<Vec<_>>()
                    .join("; ")
            })
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{Fake, Resp, Route};

    fn basic() -> JiraAuth {
        JiraAuth::Basic {
            email: "ada@acme.test".into(),
            token: "api-token".into(),
        }
    }

    /// Shapes follow the Jira Cloud REST v3 reference examples (issue, transitions, comments, myself).
    const ISSUE: &str = r#"{"key":"OPS-12","fields":{"summary":"Fix the pager","description":{"type":"doc","version":1,"content":[
      {"type":"paragraph","content":[{"type":"text","text":"Steps "},{"type":"text","text":"below","marks":[{"type":"strong"}]}]},
      {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"one"}]}]}]}]},
      "status":{"name":"In Progress","statusCategory":{"name":"In Progress"}},"priority":{"name":"High"},"issuetype":{"name":"Bug"},
      "assignee":{"displayName":"Ada"},"reporter":{"displayName":"Bob"},"labels":["oncall"],"components":[{"name":"api"}],
      "fixVersions":[{"name":"1.2"}],"parent":{"key":"OPS-1"},"duedate":"2026-03-01","created":"2026-01-01T00:00:00.000+0000","updated":"2026-01-02T00:00:00.000+0000"}}"#;

    #[test]
    fn verify_reads_identity_and_sends_basic_auth() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/rest/api/3/myself",
            vec![Resp::json(
                200,
                r#"{"accountId":"5b10ac","displayName":"Ada L","emailAddress":"ada@acme.test"}"#,
            )],
        )]);
        let mut client = JiraClient::new(&fake.base, &basic());
        let who = client.verify().unwrap();
        assert_eq!((who.display_name.as_str(), who.api_version), ("Ada L", 3));
        let expected = format!(
            "Basic {}",
            crate::codec::base64_encode(b"ada@acme.test:api-token")
        );
        assert_eq!(
            fake.seen()[0].header("authorization"),
            Some(expected.as_str())
        );
    }

    #[test]
    fn verify_falls_back_to_v2_for_server_and_uses_bearer_pat() {
        let fake = Fake::start(vec![
            Route::new("GET", "/rest/api/3/myself", vec![Resp::json(404, "{}")]),
            Route::new(
                "GET",
                "/rest/api/2/myself",
                vec![Resp::json(200, r#"{"name":"ada","displayName":"Ada"}"#)],
            ),
        ]);
        let mut client = JiraClient::new(&fake.base, &JiraAuth::Bearer("pat".into()));
        let who = client.verify().unwrap();
        assert_eq!((who.api_version, who.account_id.as_str()), (2, "ada"));
        assert_eq!(fake.seen()[1].header("authorization"), Some("Bearer pat"));
    }

    #[test]
    fn verify_failures_are_friendly() {
        let cases: [(u16, &str, &str); 4] = [
            (401, "{}", "rejected the credentials"),
            (403, "{}", "denied access"),
            (200, "<html>login</html>", "web page instead of Jira JSON"),
            (500, r#"{"errorMessages":["boom"]}"#, "server error"),
        ];
        for (status, body, expected) in cases {
            let fake = Fake::start(vec![Route::new(
                "GET",
                "/myself",
                vec![Resp::json(status, body)],
            )]);
            let err = JiraClient::new(&fake.base, &basic()).verify().unwrap_err();
            assert!(err.to_string().contains(expected), "{status}: {err}");
        }
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/myself",
            vec![Resp::json(404, "{}")],
        )]);
        assert!(
            JiraClient::new(&fake.base, &basic())
                .verify()
                .unwrap_err()
                .to_string()
                .contains("does not look like a Jira site")
        );
    }

    #[test]
    fn gateway_resolution_reads_the_cloud_id() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/_edge/tenant_info",
            vec![Resp::json(
                200,
                r#"{"cloudId":"1324a887-45db-1bf4-1e99-ef0ff456d421"}"#,
            )],
        )]);
        let base = JiraClient::gateway_base(&fake.base, "https://api.atlassian.com").unwrap();
        assert_eq!(
            base,
            "https://api.atlassian.com/ex/jira/1324a887-45db-1bf4-1e99-ef0ff456d421"
        );
        let bad = Fake::start(vec![Route::new(
            "GET",
            "/_edge/tenant_info",
            vec![Resp::json(200, "{}")],
        )]);
        assert!(JiraClient::gateway_base(&bad.base, "https://api.atlassian.com").is_err());
    }

    #[test]
    fn issue_detail_converts_adf_and_maps_fields() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/rest/api/3/issue/OPS-12",
            vec![Resp::json(200, ISSUE)],
        )]);
        let issue = JiraClient::new(&fake.base, &basic())
            .issue("OPS-12")
            .unwrap();
        assert_eq!(issue.description, "Steps **below**\n\n- one");
        assert_eq!(
            (issue.status_category.as_str(), issue.priority.as_str()),
            ("In Progress", "High")
        );
        assert_eq!(issue.components, ["api"]);
        assert_eq!(issue.parent, "OPS-1");
        assert!(issue.url.ends_with("/browse/OPS-12"));
    }

    #[test]
    fn search_pages_with_next_page_token() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/search/jql",
            vec![
                Resp::json(
                    200,
                    &format!(r#"{{"issues":[{ISSUE}],"nextPageToken":"tok-2"}}"#),
                ),
                Resp::json(200, r#"{"issues":[],"isLast":true}"#),
            ],
        )]);
        let client = JiraClient::new(&fake.base, &basic());
        let first = client
            .search("project = OPS ORDER BY created DESC", 25, None)
            .unwrap();
        assert_eq!(first.issues.len(), 1);
        assert_eq!(first.next_page_token.as_deref(), Some("tok-2"));
        let second = client
            .search("project = OPS", 25, first.next_page_token.as_deref())
            .unwrap();
        assert!(second.next_page_token.is_none());
        let seen = fake.seen();
        assert!(
            seen[0]
                .target
                .contains("jql=project%20%3D%20OPS%20ORDER%20BY%20created%20DESC&maxResults=25")
        );
        assert!(seen[1].target.contains("nextPageToken=tok-2"));
    }

    #[test]
    fn transitions_and_comments_round_trip_adf() {
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/transitions",
                vec![Resp::json(
                    200,
                    r#"{"transitions":[{"id":"31","name":"Done","to":{"name":"Done"}}]}"#,
                )],
            ),
            Route::new("POST", "/transitions", vec![Resp::json(204, "")]),
            Route::new(
                "GET",
                "/comment",
                vec![Resp::json(
                    200,
                    r#"{"comments":[{"author":{"displayName":"Bob"},"created":"2026-01-01","body":{"type":"doc","version":1,"content":[{"type":"paragraph","content":[{"type":"text","text":"ack"}]}]}}]}"#,
                )],
            ),
            Route::new("POST", "/comment", vec![Resp::json(201, "{}")]),
            Route::new("PUT", "/rest/api/3/issue/OPS-12", vec![Resp::json(204, "")]),
        ]);
        let client = JiraClient::new(&fake.base, &basic());
        let transitions = client.transitions("OPS-12").unwrap();
        assert_eq!(
            (transitions[0].id.as_str(), transitions[0].to.as_str()),
            ("31", "Done")
        );
        client.transition("OPS-12", "31").unwrap();
        assert_eq!(client.comments("OPS-12").unwrap()[0].body, "ack");
        client.add_comment("OPS-12", "**done** via Lumen").unwrap();
        client.set_description("OPS-12", "# New\n\n- a").unwrap();
        let seen = fake.seen();
        let transition: Value = serde_json::from_str(&seen[1].body).unwrap();
        assert_eq!(transition["transition"]["id"], "31");
        let comment: Value = serde_json::from_str(&seen[3].body).unwrap();
        assert_eq!(comment["body"]["type"], "doc");
        assert_eq!(
            comment["body"]["content"][0]["content"][0]["marks"][0]["type"],
            "strong"
        );
        let put: Value = serde_json::from_str(&seen[4].body).unwrap();
        assert_eq!(
            put["fields"]["description"]["content"][0]["type"],
            "heading"
        );
    }

    #[test]
    fn server_v2_writes_plain_text_bodies() {
        let fake = Fake::start(vec![
            Route::new("GET", "/rest/api/3/myself", vec![Resp::json(404, "{}")]),
            Route::new(
                "GET",
                "/rest/api/2/myself",
                vec![Resp::json(200, r#"{"name":"ada"}"#)],
            ),
            Route::new(
                "POST",
                "/rest/api/2/issue/OPS-1/comment",
                vec![Resp::json(201, "{}")],
            ),
        ]);
        let mut client = JiraClient::new(&fake.base, &JiraAuth::Bearer("pat".into()));
        client.verify().unwrap();
        client.add_comment("OPS-1", "plain *text*").unwrap();
        let sent: Value = serde_json::from_str(&fake.seen().last().unwrap().body).unwrap();
        assert_eq!(sent["body"], "plain *text*");
    }

    #[test]
    fn rate_limited_calls_say_when_to_retry() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/issue/OPS-1",
            vec![Resp::json(429, "{}").with("Retry-After", "20")],
        )]);
        let err = JiraClient::new(&fake.base, &basic())
            .issue("OPS-1")
            .unwrap_err();
        assert!(err.to_string().contains("retry in 20 s"), "{err}");
    }
}
