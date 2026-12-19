//! The Tasks page search box: a GitHub-style query (`is:pr is:open author:mira label:bug fix`)
//! parsed into qualifiers and free text, serialized back, and matched against loaded rows.

use lumen_integrations::forge::{ForgeTask, TaskKind};

/// What the `is:` / `state:` qualifier asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryState {
    Open,
    Closed,
    Merged,
    /// `is:any`: every state.
    Any,
}

/// A parsed Tasks query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskQuery {
    pub scope: Option<TaskKind>,
    pub state: Option<QueryState>,
    pub draft: Option<bool>,
    pub authors: Vec<String>,
    pub assignees: Vec<String>,
    pub labels: Vec<String>,
    pub reviewers: Vec<String>,
    pub free: String,
}

/// Split on spaces, keeping `"quoted values"` (after a `key:`) whole.
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in text.chars() {
        match ch {
            '"' => quoted = !quoted,
            ch if ch.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            ch => current.push(ch),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Parse a query. Unknown qualifiers stay in the free text, so nothing the user typed is lost.
pub fn parse_task_query(text: &str) -> TaskQuery {
    let mut query = TaskQuery::default();
    let mut free: Vec<String> = Vec::new();
    for token in tokens(text) {
        let Some((key, value)) = token.split_once(':') else {
            free.push(token);
            continue;
        };
        let value = value.trim();
        match (
            key.to_ascii_lowercase().as_str(),
            value.to_ascii_lowercase().as_str(),
        ) {
            ("is", "pr" | "pull-request" | "mr") => query.scope = Some(TaskKind::PullRequest),
            ("is", "issue") => query.scope = Some(TaskKind::Issue),
            ("is" | "state", "open" | "opened") => query.state = Some(QueryState::Open),
            ("is" | "state", "closed") => query.state = Some(QueryState::Closed),
            ("is" | "state", "merged") => query.state = Some(QueryState::Merged),
            ("is" | "state", "any" | "all") => query.state = Some(QueryState::Any),
            ("is", "draft") => query.draft = Some(true),
            ("draft", "true" | "yes") => query.draft = Some(true),
            ("draft", "false" | "no") => query.draft = Some(false),
            ("author", _) if !value.is_empty() => query.authors.push(value.to_owned()),
            ("assignee", _) if !value.is_empty() => query.assignees.push(value.to_owned()),
            ("label", _) if !value.is_empty() => query.labels.push(value.to_owned()),
            ("review-requested" | "reviewer", _) if !value.is_empty() => {
                query.reviewers.push(value.to_owned());
            }
            _ => free.push(token),
        }
    }
    query.free = free.join(" ");
    query
}

fn quote(value: &str) -> String {
    if value.contains(char::is_whitespace) {
        format!("\"{value}\"")
    } else {
        value.to_owned()
    }
}

impl TaskQuery {
    /// The query as typed back into the box, qualifiers first.
    pub fn serialize(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        match self.scope {
            Some(TaskKind::PullRequest) => parts.push("is:pr".to_owned()),
            Some(TaskKind::Issue) => parts.push("is:issue".to_owned()),
            None => {}
        }
        match self.state {
            Some(QueryState::Open) => parts.push("is:open".to_owned()),
            Some(QueryState::Closed) => parts.push("is:closed".to_owned()),
            Some(QueryState::Merged) => parts.push("is:merged".to_owned()),
            Some(QueryState::Any) => parts.push("is:any".to_owned()),
            None => {}
        }
        match self.draft {
            Some(true) => parts.push("is:draft".to_owned()),
            Some(false) => parts.push("draft:false".to_owned()),
            None => {}
        }
        for (key, values) in [
            ("author", &self.authors),
            ("assignee", &self.assignees),
            ("review-requested", &self.reviewers),
            ("label", &self.labels),
        ] {
            parts.extend(values.iter().map(|value| format!("{key}:{}", quote(value))));
        }
        if !self.free.is_empty() {
            parts.push(self.free.clone());
        }
        parts.join(" ")
    }

    /// Toggle one `key:value` qualifier (`author`, `assignee`, `label`, `review-requested`).
    pub fn toggle(&mut self, key: &str, value: &str) {
        let list = match key {
            "author" => &mut self.authors,
            "assignee" => &mut self.assignees,
            "label" => &mut self.labels,
            "review-requested" => &mut self.reviewers,
            _ => return,
        };
        if let Some(at) = list.iter().position(|v| v.eq_ignore_ascii_case(value)) {
            list.remove(at);
        } else {
            list.push(value.to_owned());
        }
    }

    /// Whether `key:value` is set.
    pub fn has(&self, key: &str, value: &str) -> bool {
        let list = match key {
            "author" => &self.authors,
            "assignee" => &self.assignees,
            "label" => &self.labels,
            "review-requested" => &self.reviewers,
            _ => return false,
        };
        list.iter().any(|v| v.eq_ignore_ascii_case(value))
    }

    /// The state the rows must be in; `default_open` decides when the query names none.
    pub fn state_or(&self, default_open: bool) -> QueryState {
        self.state.unwrap_or(if default_open {
            QueryState::Open
        } else {
            QueryState::Any
        })
    }

    /// Whether `task` passes every qualifier and contains every free word (`@me` is unknown).
    pub fn matches(&self, task: &ForgeTask, default_open: bool) -> bool {
        self.matches_with_viewer(task, default_open, None)
    }

    /// Whether `task` passes every qualifier and contains every free word. `viewer` resolves
    /// `@me` against the authenticated login; `None` leaves `@me` unconstrained.
    pub fn matches_with_viewer(
        &self,
        task: &ForgeTask,
        default_open: bool,
        viewer: Option<&str>,
    ) -> bool {
        if self.scope.is_some_and(|scope| scope != task.kind) {
            return false;
        }
        let state = task.state.trim().to_ascii_lowercase();
        let state_ok = match self.state_or(default_open) {
            QueryState::Any => true,
            QueryState::Merged => state.contains("merge"),
            QueryState::Closed => matches!(
                state.as_str(),
                "closed" | "done" | "completed" | "canceled" | "cancelled" | "resolved"
            ),
            QueryState::Open => !matches!(
                state.as_str(),
                "closed" | "merged" | "done" | "completed" | "canceled" | "cancelled" | "resolved"
            ),
        };
        if !state_ok {
            return false;
        }
        if self.draft.is_some_and(|draft| draft != task.draft) {
            return false;
        }
        let has_any = |wanted: &[String], have: &[String]| {
            wanted.is_empty()
                || wanted.iter().any(|want| {
                    if want.eq_ignore_ascii_case("@me") {
                        match viewer.map(str::trim).filter(|login| !login.is_empty()) {
                            Some(login) => have.iter().any(|name| name.eq_ignore_ascii_case(login)),
                            // No viewer known: `@me` does not exclude rows.
                            None => true,
                        }
                    } else {
                        have.iter().any(|name| name.eq_ignore_ascii_case(want))
                    }
                })
        };
        if !has_any(&self.authors, std::slice::from_ref(&task.author)) {
            return false;
        }
        let assignees: Vec<String> = if task.assignees.is_empty() && !task.assignee.is_empty() {
            task.assignee.split(", ").map(str::to_owned).collect()
        } else {
            task.assignees.clone()
        };
        if !has_any(&self.assignees, &assignees)
            || !has_any(&self.reviewers, &task.reviewers)
            || !has_any(&self.labels, &task.labels)
        {
            return false;
        }
        let haystack = format!(
            "{} {} {} {}",
            task.title,
            task.id,
            task.author,
            task.labels.join(" ")
        )
        .to_ascii_lowercase();
        self.free
            .split_whitespace()
            .all(|word| haystack.contains(&word.to_ascii_lowercase()))
    }
}

/// The query a tab opens with, as the reference's `getTaskPresetQuery`.
pub(crate) fn preset_query(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::PullRequest => "is:pr is:open",
        TaskKind::Issue => "is:issue is:open",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(kind: TaskKind, state: &str) -> ForgeTask {
        ForgeTask {
            id: "#1".into(),
            title: "Fix flaky reconnect".into(),
            state: state.into(),
            kind,
            author: "mira".into(),
            assignees: vec!["jun".into()],
            labels: vec!["bug".into(), "good first issue".into()],
            reviewers: vec!["ana".into()],
            ..ForgeTask::default()
        }
    }

    #[test]
    fn parses_qualifiers_quotes_and_free_text() {
        let query = parse_task_query(
            "is:pr is:open author:mira label:\"good first issue\" is:draft reconnect flaky",
        );
        assert_eq!(query.scope, Some(TaskKind::PullRequest));
        assert_eq!(query.state, Some(QueryState::Open));
        assert_eq!(query.draft, Some(true));
        assert_eq!(query.authors, vec!["mira"]);
        assert_eq!(query.labels, vec!["good first issue"]);
        assert_eq!(query.free, "reconnect flaky");
    }

    #[test]
    fn unknown_qualifiers_stay_in_the_free_text() {
        let query = parse_task_query("milestone:v2 is:issue");
        assert_eq!(query.free, "milestone:v2");
        assert_eq!(query.scope, Some(TaskKind::Issue));
    }

    #[test]
    fn serialize_round_trips_a_parsed_query() {
        let text =
            "is:pr is:open author:mira review-requested:ana label:\"good first issue\" flaky";
        assert_eq!(parse_task_query(text).serialize(), text);
        assert_eq!(parse_task_query("").serialize(), "");
    }

    #[test]
    fn toggle_adds_and_removes_a_qualifier() {
        let mut query = parse_task_query("is:pr");
        query.toggle("author", "mira");
        assert!(query.has("author", "MIRA"));
        assert_eq!(query.serialize(), "is:pr author:mira");
        query.toggle("author", "mira");
        assert_eq!(query.serialize(), "is:pr");
        query.toggle("bogus", "x");
        assert_eq!(query.serialize(), "is:pr");
    }

    #[test]
    fn matching_follows_scope_state_people_labels_and_words() {
        let pr = task(TaskKind::PullRequest, "OPEN");
        assert!(parse_task_query("is:pr is:open author:mira").matches(&pr, true));
        assert!(!parse_task_query("is:issue").matches(&pr, true));
        assert!(!parse_task_query("is:closed").matches(&pr, true));
        assert!(parse_task_query("assignee:JUN label:bug review-requested:ana").matches(&pr, true));
        assert!(!parse_task_query("author:zed").matches(&pr, true));
        assert!(parse_task_query("reconnect FLAKY").matches(&pr, true));
        assert!(!parse_task_query("nothing like it").matches(&pr, true));
        // `@me` is the viewer, unknown to the rows: it does not filter.
        assert!(parse_task_query("author:@me").matches(&pr, true));
        let merged = task(TaskKind::PullRequest, "MERGED");
        assert!(!parse_task_query("is:open").matches(&merged, true));
        assert!(parse_task_query("is:merged").matches(&merged, true));
        assert!(parse_task_query("is:any").matches(&merged, true));
        // No `is:` word: the page's default decides.
        assert!(!parse_task_query("").matches(&merged, true));
        assert!(parse_task_query("").matches(&merged, false));
    }

    #[test]
    fn at_me_resolves_to_the_viewer_login() {
        let pr = task(TaskKind::PullRequest, "OPEN");
        assert!(parse_task_query("author:@me").matches_with_viewer(&pr, true, Some("mira")));
        assert!(!parse_task_query("author:@me").matches_with_viewer(&pr, true, Some("bob")));
        assert!(!parse_task_query("assignee:@me").matches_with_viewer(&pr, true, Some("mira")));
        assert!(parse_task_query("assignee:@me").matches_with_viewer(&pr, true, Some("jun")));
        assert!(
            !parse_task_query("review-requested:@me").matches_with_viewer(&pr, true, Some("bob"))
        );
    }

    #[test]
    fn draft_qualifier_filters_both_ways() {
        let mut draft = task(TaskKind::PullRequest, "OPEN");
        draft.draft = true;
        assert!(parse_task_query("is:draft").matches(&draft, true));
        assert!(!parse_task_query("draft:false").matches(&draft, true));
        assert!(
            parse_task_query("draft:false").matches(&task(TaskKind::PullRequest, "OPEN"), true)
        );
    }

    #[test]
    fn presets_open_each_tab() {
        assert_eq!(preset_query(TaskKind::PullRequest), "is:pr is:open");
        assert_eq!(preset_query(TaskKind::Issue), "is:issue is:open");
    }
}
