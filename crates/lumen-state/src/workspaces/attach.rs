//! Linked work of a workspace (Edit Details): the reviews and tasks a worktree keeps together.
//! A reference is typed or pasted into the search field and parsed locally; nothing is fetched.

use serde::{Deserialize, Serialize};

use super::link::{LinkKind, parse_selector};
use crate::i18n::{Arg, tr, tr_args};

/// Most references one workspace keeps.
pub(crate) const MAX_LINKS: usize = 40;

/// How a reference is shown: pull request, merge request or issue/task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkRefKind {
    Pr,
    Mr,
    Issue,
}

/// One reference attached to a workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceLink {
    pub kind: LinkRefKind,
    /// The number (`42`) or the tracker key (`LUM-42`).
    pub number: String,
    /// The pasted URL, or empty for a bare number or key.
    #[serde(default)]
    pub url: String,
}

impl WorkspaceLink {
    /// Whether the reference is a review (a pull or merge request) and not a task.
    pub const fn is_review(&self) -> bool {
        !matches!(self.kind, LinkRefKind::Issue)
    }

    /// `PR #42`, `MR !42`, `Issue #42` or the tracker key.
    pub fn label(&self) -> String {
        let arg = [("number", Arg::Str(&self.number))];
        match self.kind {
            LinkRefKind::Pr => tr_args("overlay.details.links.pr", &arg),
            LinkRefKind::Mr => tr_args("overlay.details.links.mr", &arg),
            LinkRefKind::Issue if self.number.chars().all(|ch| ch.is_ascii_digit()) => {
                tr_args("overlay.details.links.issue", &arg)
            }
            LinkRefKind::Issue => self.number.clone(),
        }
    }

    /// The provider named by the URL host, when there is one.
    pub fn provider(&self) -> String {
        let host = self
            .url
            .split_once("://")
            .map_or("", |(_, rest)| rest.split('/').next().unwrap_or(""));
        if host.contains("gitlab") {
            "GitLab".to_owned()
        } else if host.contains("github") {
            "GitHub".to_owned()
        } else if self.kind == LinkRefKind::Issue
            && !self.number.chars().all(|c| c.is_ascii_digit())
        {
            tr("overlay.details.links.tracker")
        } else {
            String::new()
        }
    }

    fn same_as(&self, other: &Self) -> bool {
        self.kind == other.kind && self.number == other.number
    }
}

/// The tabs above the reference field: any source, or numbers read as GitHub issues.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkTab {
    #[default]
    Smart,
    Github,
}

fn tracker_key(text: &str) -> Option<String> {
    let (project, number) = text.split_once('-')?;
    let project_ok = project.len() >= 2
        && project
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase())
        && project
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    let number_ok = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
    (project_ok && number_ok).then(|| text.to_owned())
}

/// Turn what the user typed into a reference: a forge URL, `#42`, `!42`, `42` or `LUM-42`.
///
/// # Errors
///
/// Returns the message to show when the text is not a reference.
pub fn parse_reference(input: &str, tab: LinkTab) -> Result<WorkspaceLink, String> {
    let text = input.trim();
    if let Some(key) = tracker_key(text) {
        return Ok(WorkspaceLink {
            kind: LinkRefKind::Issue,
            number: key,
            url: String::new(),
        });
    }
    let query = parse_selector(text).map_err(|_unparsed| tr("overlay.details.links.no_match"))?;
    let number = query.number.unwrap_or(0).to_string();
    let merge = text.contains("merge_requests") || text.starts_with('!');
    let kind = match query.kind {
        Some(LinkKind::Issue) => LinkRefKind::Issue,
        Some(LinkKind::PullRequest) if merge => LinkRefKind::Mr,
        Some(LinkKind::PullRequest) => LinkRefKind::Pr,
        None if tab == LinkTab::Github => LinkRefKind::Issue,
        None => LinkRefKind::Pr,
    };
    let url = if text.contains("://") {
        text.to_owned()
    } else {
        String::new()
    };
    Ok(WorkspaceLink { kind, number, url })
}

/// Append `link` unless the workspace already has it.
///
/// # Errors
///
/// Returns the message to show for a duplicate or a full list.
pub(crate) fn append_link(
    links: &mut Vec<WorkspaceLink>,
    link: WorkspaceLink,
) -> Result<(), String> {
    if links.iter().any(|existing| existing.same_as(&link)) {
        return Err(tr("overlay.details.links.duplicate"));
    }
    if links.len() >= MAX_LINKS {
        return Err(tr("overlay.details.links.too_many"));
    }
    links.push(link);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_numbers_urls_and_keys() {
        let pr = parse_reference("#12", LinkTab::Smart).expect("number");
        assert_eq!((pr.kind, pr.number.as_str()), (LinkRefKind::Pr, "12"));
        let issue = parse_reference("12", LinkTab::Github).expect("number");
        assert_eq!(issue.kind, LinkRefKind::Issue);
        let mr = parse_reference("!7", LinkTab::Smart).expect("mr");
        assert_eq!(mr.kind, LinkRefKind::Mr);
        let url = parse_reference("https://github.com/o/r/pull/9", LinkTab::Smart).expect("url");
        assert_eq!((url.kind, url.number.as_str()), (LinkRefKind::Pr, "9"));
        assert!(url.url.starts_with("https://"));
        let gitlab = parse_reference("https://gitlab.com/o/r/-/merge_requests/3", LinkTab::Smart)
            .expect("mr");
        assert_eq!(gitlab.kind, LinkRefKind::Mr);
        let key = parse_reference("LUM-42", LinkTab::Smart).expect("key");
        assert_eq!(
            (key.kind, key.number.as_str()),
            (LinkRefKind::Issue, "LUM-42")
        );
        assert!(parse_reference("fix the flaky test", LinkTab::Smart).is_err());
    }

    #[test]
    fn duplicates_are_refused() {
        let mut links = Vec::new();
        let link = parse_reference("#1", LinkTab::Smart).expect("number");
        assert!(append_link(&mut links, link.clone()).is_ok());
        assert!(append_link(&mut links, link).is_err());
        assert_eq!(links.len(), 1);
    }
}
