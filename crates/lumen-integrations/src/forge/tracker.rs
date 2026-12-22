//! Issue pages for the trackers that are not a code host: Linear and Jira. One issue with its
//! comments, a comment and a move to another workflow status, through the accounts of
//! Settings > Integrations (or the `LINEAR_API_KEY` / `JIRA_*` environment).

use super::net::env_nonempty;
use super::{CommentItem, JiraAuth, JiraClient, LinearClient, LinearUpdate, PrDetail, PrStatus};
use crate::accounts::{self, AuthKind, Provider};

/// A workflow status the issue can move to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackerMove {
    /// Linear state id, or Jira transition id.
    pub id: String,
    /// Status name shown on the button.
    pub name: String,
}

/// An issue of a tracker: the page data and the moves open to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackerIssue {
    pub detail: PrDetail,
    pub moves: Vec<TrackerMove>,
}

/// Whether `source` names a tracker handled here.
#[must_use]
pub fn is_tracker(source: &str) -> bool {
    matches!(source, "linear" | "jira")
}

fn linear_client() -> Result<LinearClient, String> {
    if let Some(key) = env_nonempty("LINEAR_API_KEY") {
        return Ok(LinearClient::new(&key, false));
    }
    let cred = accounts::credential(Provider::Linear, "").ok_or_else(|| {
        "Linear is not configured: connect it under Settings > Integrations, or set LINEAR_API_KEY"
            .to_owned()
    })?;
    Ok(LinearClient::new(
        &cred.secret,
        cred.account.auth == AuthKind::OAuth,
    ))
}

fn jira_client() -> Result<JiraClient, String> {
    let token = env_nonempty("JIRA_API_TOKEN").or_else(|| env_nonempty("JIRA_TOKEN"));
    if let (Some(base), Some(email), Some(token)) = (
        env_nonempty("JIRA_BASE_URL"),
        env_nonempty("JIRA_EMAIL"),
        token,
    ) {
        return Ok(JiraClient::new(&base, &JiraAuth::Basic { email, token }));
    }
    let cred = accounts::credential(Provider::Jira, "").ok_or_else(|| {
        "Jira is not configured: connect it under Settings > Integrations, or set JIRA_BASE_URL, JIRA_EMAIL and JIRA_API_TOKEN"
            .to_owned()
    })?;
    let auth = if cred.account.user.trim().is_empty() {
        JiraAuth::Bearer(cred.secret.clone())
    } else {
        JiraAuth::Basic {
            email: cred.account.user.trim().to_owned(),
            token: cred.secret.clone(),
        }
    };
    Ok(JiraClient::new(&cred.account.base_url, &auth))
}

fn status(title: String, state: String, url: String) -> PrStatus {
    PrStatus {
        title,
        state,
        url,
        ..PrStatus::default()
    }
}

/// Load issue `key` (`ENG-12`, `OPS-7`) of tracker `source`.
///
/// # Errors
/// The tracker is not configured, unreachable, or has no such issue.
pub fn tracker_issue(source: &str, key: &str) -> Result<TrackerIssue, String> {
    match source {
        "linear" => {
            let client = linear_client()?;
            let issue = client.issue(key).map_err(String::from)?;
            let moves = client
                .teams()
                .map(|teams| {
                    teams
                        .into_iter()
                        .find(|team| team.key == issue.team)
                        .map(|team| {
                            team.states
                                .into_iter()
                                .filter(|state| state.name != issue.state)
                                .map(|state| TrackerMove {
                                    id: state.id,
                                    name: state.name,
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            let detail = PrDetail {
                pr: status(
                    format!("{} {}", issue.identifier, issue.title),
                    issue.state,
                    issue.url,
                ),
                body: issue.description,
                author: issue.creator,
                comments: issue
                    .comments
                    .into_iter()
                    .map(|c| CommentItem {
                        author: c.author,
                        body: c.body,
                        created_at: c.created_at,
                        ..CommentItem::default()
                    })
                    .collect(),
                labels: issue.labels,
                assignees: Some(issue.assignee)
                    .filter(|name| !name.is_empty())
                    .into_iter()
                    .collect(),
                ..PrDetail::default()
            };
            Ok(TrackerIssue { detail, moves })
        }
        "jira" => {
            let client = jira_client()?;
            let issue = client.issue(key).map_err(String::from)?;
            let comments = client
                .comments(key)
                .map_err(String::from)?
                .into_iter()
                .map(|c| CommentItem {
                    author: c.author,
                    body: c.body,
                    created_at: c.created,
                    ..CommentItem::default()
                })
                .collect();
            let moves = client
                .transitions(key)
                .map(|list| {
                    list.into_iter()
                        .map(|t| TrackerMove {
                            id: t.id,
                            name: if t.to.is_empty() { t.name } else { t.to },
                        })
                        .collect()
                })
                .unwrap_or_default();
            let detail = PrDetail {
                pr: status(
                    format!("{} {}", issue.key, issue.summary),
                    issue.status,
                    issue.url,
                ),
                body: issue.description,
                author: issue.reporter,
                comments,
                labels: issue.labels,
                assignees: Some(issue.assignee)
                    .filter(|name| !name.is_empty())
                    .into_iter()
                    .collect(),
                ..PrDetail::default()
            };
            Ok(TrackerIssue { detail, moves })
        }
        other => Err(format!("unknown tracker '{other}'")),
    }
}

/// Comment on issue `key` of tracker `source`.
///
/// # Errors
/// The tracker is not configured or refused the comment.
pub fn tracker_comment(source: &str, key: &str, body: &str) -> Result<(), String> {
    if body.trim().is_empty() {
        return Err("comment body is required".to_owned());
    }
    match source {
        "linear" => linear_client()?.comment(key, body).map_err(String::from),
        "jira" => jira_client()?.add_comment(key, body).map_err(String::from),
        other => Err(format!("unknown tracker '{other}'")),
    }
}

/// Move issue `key` to `target` (a [`TrackerMove::id`]).
///
/// # Errors
/// The tracker is not configured or refused the move.
pub fn tracker_move(source: &str, key: &str, target: &str) -> Result<(), String> {
    match source {
        "linear" => linear_client()?
            .update(
                key,
                &LinearUpdate {
                    state_id: Some(target.to_owned()),
                    ..LinearUpdate::default()
                },
            )
            .map_err(String::from),
        "jira" => jira_client()?.transition(key, target).map_err(String::from),
        other => Err(format!("unknown tracker '{other}'")),
    }
}
