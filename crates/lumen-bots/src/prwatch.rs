//! Pull-request watch: polls the configured GitHub-compatible repositories and reports new,
//! updated, merged and closed pull requests since the last poll.

use std::time::Duration;

use serde_json::Value;

use crate::connector::net::{Http, validate_endpoint};
use crate::model::{Bot, SeenPr};
use crate::secrets::{SERVICE, SecretStore, account};

/// The public GitHub API.
pub const DEFAULT_ENDPOINT: &str = "https://api.github.com";
/// Most open pull requests read per repository.
pub const PER_REPO_CAP: usize = 50;
/// Most pull requests remembered between polls.
pub const SEEN_CAP: usize = 400;

/// What happened to a pull request since the last poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrEventKind {
    Opened,
    Updated,
    Merged,
    Closed,
}

impl PrEventKind {
    /// Short English label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Opened => "opened",
            Self::Updated => "updated",
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }
}

/// One change to report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrEvent {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub kind: PrEventKind,
}

impl PrEvent {
    /// One line for the activity log and chat announcement.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "{}#{} {}: {}",
            self.repo,
            self.number,
            self.kind.label(),
            self.title
        )
    }

    /// The prompt sent to the bot when the event fires.
    #[must_use]
    pub fn prompt(&self) -> String {
        let what = match self.kind {
            PrEventKind::Opened => "was opened",
            PrEventKind::Updated => "was updated",
            PrEventKind::Merged => "was merged",
            PrEventKind::Closed => "was closed",
        };
        format!(
            "Pull request {}#{} {what}: {}\n{}\nCheck it and report what needs attention. Do not comment on the forge unless the owner asked.",
            self.repo, self.number, self.title, self.url
        )
    }
}

/// One pull request as the forge API returned it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemotePr {
    pub number: u64,
    pub title: String,
    pub updated_at: String,
    pub html_url: String,
    pub state: String,
    pub merged: bool,
}

/// Parse a GitHub `GET /repos/{owner}/{repo}/pulls` response body.
#[must_use]
pub fn parse_pulls(body: &Value) -> Vec<RemotePr> {
    let Some(items) = body.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let number = item.get("number").and_then(Value::as_u64)?;
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let state = item
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("open")
                .to_owned();
            let merged = item.get("merged_at").and_then(Value::as_str).is_some();
            Some(RemotePr {
                number,
                title,
                updated_at: item
                    .get("updated_at")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                html_url: item
                    .get("html_url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                state,
                merged,
            })
        })
        .take(PER_REPO_CAP)
        .collect()
}

/// Compare the remembered open pull requests with a fresh poll.
///
/// `seen` holds the open pull requests from the last poll; the returned list is the new state
/// (open pull requests only) and the events to report.
#[must_use]
pub fn diff(seen: &[SeenPr], repo: &str, now: &[RemotePr]) -> (Vec<SeenPr>, Vec<PrEvent>) {
    let mut events = Vec::new();
    let mut next = Vec::new();
    for pr in now {
        if pr.state != "open" || pr.merged {
            continue;
        }
        let previous = seen
            .iter()
            .find(|old| old.repo == repo && old.number == pr.number);
        let event = match previous {
            None => Some(PrEventKind::Opened),
            Some(old) if old.updated_at != pr.updated_at => Some(PrEventKind::Updated),
            Some(_) => None,
        };
        if let Some(kind) = event {
            events.push(PrEvent {
                repo: repo.to_owned(),
                number: pr.number,
                title: pr.title.clone(),
                url: pr.html_url.clone(),
                kind,
            });
        }
        next.push(SeenPr {
            repo: repo.to_owned(),
            number: pr.number,
            updated_at: pr.updated_at.clone(),
            title: pr.title.clone(),
        });
    }
    for old in seen.iter().filter(|old| old.repo == repo) {
        let still_open = now
            .iter()
            .any(|pr| pr.number == old.number && pr.state == "open" && !pr.merged);
        if still_open {
            continue;
        }
        let closed = now.iter().find(|pr| pr.number == old.number);
        if let Some(pr) = closed
            && pr.state == "open"
        {
            continue;
        }
        events.push(PrEvent {
            repo: repo.to_owned(),
            number: old.number,
            title: closed.map_or_else(|| old.title.clone(), |pr| pr.title.clone()),
            url: closed.map_or_else(String::new, |pr| pr.html_url.clone()),
            kind: if closed.is_some_and(|pr| pr.merged) {
                PrEventKind::Merged
            } else {
                PrEventKind::Closed
            },
        });
    }
    next.truncate(SEEN_CAP);
    (next, events)
}

/// Poll every repository of `bot.pr_watch` and return the events, the new `seen` list and a log
/// line when polling failed.
///
/// # Errors
/// The reason a repository could not be read (the token is never included).
pub fn poll(
    bot: &Bot,
    secrets: &dyn SecretStore,
    now: u64,
) -> Result<(Vec<SeenPr>, Vec<PrEvent>), String> {
    let config = &bot.pr_watch;
    let endpoint = if config.endpoint.trim().is_empty() {
        DEFAULT_ENDPOINT.to_owned()
    } else {
        config.endpoint.trim().trim_end_matches('/').to_owned()
    };
    validate_endpoint(&endpoint)?;
    let token = secrets
        .get(SERVICE, &account(&bot.id, "pr_watch", "token"))
        .ok()
        .flatten()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let http = Http::new(Duration::from_secs(10));
    let mut headers: Vec<(&str, String)> = vec![
        ("Accept", "application/vnd.github+json".to_owned()),
        ("X-GitHub-Api-Version", "2022-11-28".to_owned()),
        ("User-Agent", "lumen-bots".to_owned()),
    ];
    if let Some(token) = &token {
        headers.push(("Authorization", format!("Bearer {token}")));
    }
    let mut seen: Vec<SeenPr> = config.seen.clone();
    let mut events = Vec::new();
    for repo in &config.repos {
        let repo = repo.trim();
        if repo.is_empty() {
            continue;
        }
        if repo.matches('/').count() != 1 || repo.contains("..") {
            return Err(format!("repository {repo} must look like owner/name"));
        }
        let url = format!("{endpoint}/repos/{repo}/pulls?state=all&per_page={PER_REPO_CAP}");
        let reply = http
            .get(&url, &headers, &[token.as_deref().unwrap_or_default()])
            .map_err(|err| format!("{repo}: {}", err.message))?;
        if !(200..300).contains(&reply.status) {
            let message = reply
                .json
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("request refused");
            return Err(format!(
                "{repo}: GitHub answered {}: {message}",
                reply.status
            ));
        }
        let remote = parse_pulls(&reply.json);
        let previous: Vec<SeenPr> = seen
            .iter()
            .filter(|old| old.repo == repo)
            .cloned()
            .collect();
        let (updated, mut found) = diff(&previous, repo, &remote);
        seen.retain(|old| old.repo != repo);
        seen.extend(updated);
        events.append(&mut found);
    }
    let wanted: Vec<&str> = config.repos.iter().map(|repo| repo.trim()).collect();
    seen.retain(|old| wanted.iter().any(|repo| *repo == old.repo));
    seen.truncate(SEEN_CAP);
    let _ = now;
    Ok((seen, events))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeHttp, HttpResponse};
    use crate::model::PrWatch;
    use crate::secrets::MemorySecretStore;
    use serde_json::json;

    fn remote(number: u64, title: &str, updated: &str, state: &str, merged: bool) -> RemotePr {
        RemotePr {
            number,
            title: title.into(),
            updated_at: updated.into(),
            html_url: format!("https://forge.local/pr/{number}"),
            state: state.into(),
            merged,
        }
    }

    #[test]
    fn diff_reports_opened_updated_merged_and_closed() {
        let seen = vec![
            SeenPr {
                repo: "o/r".into(),
                number: 1,
                updated_at: "t1".into(),
                title: "one".into(),
            },
            SeenPr {
                repo: "o/r".into(),
                number: 2,
                updated_at: "t1".into(),
                title: "two".into(),
            },
            SeenPr {
                repo: "o/r".into(),
                number: 3,
                updated_at: "t1".into(),
                title: "three".into(),
            },
        ];
        let now = vec![
            remote(1, "one", "t1", "open", false),
            remote(2, "two", "t2", "open", false),
            remote(4, "four", "t1", "open", false),
            remote(5, "five", "t1", "closed", true),
        ];
        let (next, events) = diff(&seen, "o/r", &now);
        let kinds: Vec<(u64, PrEventKind)> = events.iter().map(|e| (e.number, e.kind)).collect();
        assert!(kinds.contains(&(2, PrEventKind::Updated)));
        assert!(kinds.contains(&(4, PrEventKind::Opened)));
        assert!(kinds.contains(&(3, PrEventKind::Closed)));
        assert_eq!(kinds.len(), 3);
        assert_eq!(next.len(), 3);
        assert!(next.iter().all(|pr| pr.repo == "o/r"));
    }

    #[test]
    fn poll_against_a_fake_github_reads_pulls_and_sends_the_token() {
        let server = FakeHttp::start(|req| {
            assert!(req.path.starts_with("/repos/o/r/pulls"));
            assert_eq!(req.header("Authorization"), Some("Bearer secret-token"));
            HttpResponse::json(&json!([
                {"number": 7, "title": "Add cache", "updated_at": "2026-01-01T00:00:00Z",
                 "html_url": "https://forge.local/o/r/pull/7", "state": "open", "merged_at": null, "draft": false}
            ]))
        });
        let secrets = MemorySecretStore::default();
        secrets
            .put(SERVICE, &account("b", "pr_watch", "token"), "secret-token")
            .expect("secret");
        let bot = Bot {
            id: "b".into(),
            name: "Ada".into(),
            folder: "ada".into(),
            pr_watch: PrWatch {
                enabled: true,
                repos: vec!["o/r".into()],
                endpoint: server.url(),
                ..PrWatch::default()
            },
            ..Bot::default()
        };
        let (seen, events) = poll(&bot, &secrets, 100).expect("poll");
        assert_eq!(seen.len(), 1);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, PrEventKind::Opened);
        assert_eq!(events[0].number, 7);
        assert!(events[0].prompt().contains("Add cache"));
        // A second poll with the same answer reports nothing.
        let mut second = bot.clone();
        second.pr_watch.seen = seen;
        let (_, again) = poll(&second, &secrets, 200).expect("poll");
        assert!(again.is_empty());
        let _ = server.requests();
    }

    #[test]
    fn bad_repository_and_http_errors_are_reported_without_the_token() {
        let server = FakeHttp::start(|_| {
            HttpResponse::status_json(401, &json!({"message": "Bad credentials"}))
        });
        let bot = Bot {
            id: "b".into(),
            folder: "ada".into(),
            pr_watch: PrWatch {
                enabled: true,
                repos: vec!["o/r".into()],
                endpoint: server.url(),
                ..PrWatch::default()
            },
            ..Bot::default()
        };
        let secrets = MemorySecretStore::default();
        secrets
            .put(SERVICE, &account("b", "pr_watch", "token"), "secret-token")
            .expect("secret");
        let err = poll(&bot, &secrets, 1).expect_err("error");
        assert!(err.contains("401") && !err.contains("secret-token"));
        let mut bad = bot.clone();
        bad.pr_watch.repos = vec!["nope".into()];
        assert!(poll(&bad, &secrets, 1).is_err());
        let mut remote_endpoint = bot;
        remote_endpoint.pr_watch.endpoint = "http://198.51.100.1".into();
        assert!(poll(&remote_endpoint, &secrets, 1).is_err());
    }
}
