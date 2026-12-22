//! Edit a pull/merge request or issue (title, description, labels, assignees, requested
//! reviewers), react to it or to its comments, and read the reactions back. GitHub drives `gh`,
//! GitLab `glab`; nothing here talks to a host any other way.

use std::path::Path;

use serde_json::Value;

use super::github::non_empty_selector as gh_selector;
use super::gitlab::{non_empty_selector as gl_selector, resolve_mr_iid, run_glab};
use super::process::run_cli;
use super::remote::detect_remote;
use super::review::{reactions_of, text_of};
use super::{CLI_OUTPUT_CAP, CLI_TIMEOUT, Reaction, TaskKind};

/// What changes on a pull/merge request or issue. `None` and empty lists leave a part alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub add_labels: Vec<String>,
    pub remove_labels: Vec<String>,
    pub add_assignees: Vec<String>,
    pub remove_assignees: Vec<String>,
    pub add_reviewers: Vec<String>,
    pub remove_reviewers: Vec<String>,
}

impl PrEdit {
    /// Whether the edit changes nothing.
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.body.is_none()
            && self.add_labels.is_empty()
            && self.remove_labels.is_empty()
            && self.add_assignees.is_empty()
            && self.remove_assignees.is_empty()
            && self.add_reviewers.is_empty()
            && self.remove_reviewers.is_empty()
    }
}

fn push_unique(out: &mut Vec<String>, name: &str) {
    if !name.is_empty() && !out.iter().any(|seen| seen.eq_ignore_ascii_case(name)) {
        out.push(name.to_owned());
    }
}

/// `a, b\nc` as `[a, b, c]`: names split on commas and line breaks, trimmed, without repeats.
pub fn parse_names(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in text.split([',', '\n']).map(str::trim) {
        push_unique(&mut out, name);
    }
    out
}

/// User logins separated by commas or spaces; a leading `@` is dropped.
pub fn parse_people(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in text.split(|c: char| c == ',' || c.is_whitespace()) {
        push_unique(&mut out, name.trim().trim_start_matches('@'));
    }
    out
}

/// What to add and what to remove so that `current` becomes `wanted` (case-insensitive match;
/// additions keep the wanted spelling).
pub fn diff_names(current: &[String], wanted: &[String]) -> (Vec<String>, Vec<String>) {
    let has = |list: &[String], name: &str| list.iter().any(|n| n.eq_ignore_ascii_case(name));
    let add = wanted
        .iter()
        .filter(|name| !has(current, name))
        .cloned()
        .collect();
    let remove = current
        .iter()
        .filter(|name| !has(wanted, name))
        .cloned()
        .collect();
    (add, remove)
}

fn require_title(edit: &PrEdit) -> Result<(), String> {
    match &edit.title {
        Some(title) if title.trim().is_empty() => Err("a title is required".to_owned()),
        _ => Ok(()),
    }
}

/// `gh {pr|issue} edit` arguments for `edit`.
fn github_edit_args(selector: &str, kind: TaskKind, edit: &PrEdit) -> Vec<String> {
    let noun = if kind == TaskKind::PullRequest {
        "pr"
    } else {
        "issue"
    };
    let mut args = vec![noun.to_owned(), "edit".to_owned(), selector.to_owned()];
    if let Some(title) = &edit.title {
        args.push(format!("--title={}", title.trim()));
    }
    if let Some(body) = &edit.body {
        args.push(format!("--body={body}"));
    }
    let lists: [(&str, &Vec<String>); 6] = [
        ("--add-label", &edit.add_labels),
        ("--remove-label", &edit.remove_labels),
        ("--add-assignee", &edit.add_assignees),
        ("--remove-assignee", &edit.remove_assignees),
        ("--add-reviewer", &edit.add_reviewers),
        ("--remove-reviewer", &edit.remove_reviewers),
    ];
    for (flag, names) in lists {
        for name in names {
            args.push(format!("{flag}={name}"));
        }
    }
    args
}

/// Edit a GitHub pull request or issue.
pub(super) fn github_edit(
    cwd: &Path,
    selector: &str,
    kind: TaskKind,
    edit: &PrEdit,
) -> Result<String, String> {
    let selector = gh_selector(selector).map_err(String::from)?;
    if edit.is_empty() {
        return Err("nothing to change".to_owned());
    }
    require_title(edit)?;
    if kind == TaskKind::Issue
        && (!edit.add_reviewers.is_empty() || !edit.remove_reviewers.is_empty())
    {
        return Err("issues have no reviewers".to_owned());
    }
    let owned = github_edit_args(selector, kind, edit);
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();
    run_cli("gh", &args, Some(cwd), CLI_TIMEOUT, CLI_OUTPUT_CAP).map_err(String::from)?;
    Ok(format!("updated {selector}"))
}

/// `glab {mr|issue} update` arguments for `edit`.
fn gitlab_edit_args(iid: &str, kind: TaskKind, edit: &PrEdit) -> Vec<String> {
    let noun = if kind == TaskKind::PullRequest {
        "mr"
    } else {
        "issue"
    };
    let mut args = vec![noun.to_owned(), "update".to_owned(), iid.to_owned()];
    if let Some(title) = &edit.title {
        args.push(format!("--title={}", title.trim()));
    }
    if let Some(body) = &edit.body {
        // A lone `-` would open an editor.
        let text = if body.trim() == "-" { "- " } else { body };
        args.push(format!("--description={text}"));
    }
    let lists: [(&str, &str, &Vec<String>); 6] = [
        ("--label", "", &edit.add_labels),
        ("--unlabel", "", &edit.remove_labels),
        ("--assignee", "+", &edit.add_assignees),
        ("--assignee", "-", &edit.remove_assignees),
        ("--reviewer", "+", &edit.add_reviewers),
        ("--reviewer", "-", &edit.remove_reviewers),
    ];
    for (flag, prefix, names) in lists {
        for name in names {
            args.push(format!("{flag}={prefix}{name}"));
        }
    }
    args
}

/// The issue number inside an issue selector (`12`, `#12` or a URL ending in the number).
fn gitlab_issue_iid(selector: &str) -> Result<String, String> {
    let iid = gl_selector(selector)
        .map_err(String::from)?
        .trim_start_matches('#')
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_owned();
    if iid.is_empty() || !iid.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("not an issue number: '{selector}'"));
    }
    Ok(iid)
}

/// Edit a GitLab merge request or issue.
pub(super) fn gitlab_edit(
    cwd: &Path,
    selector: &str,
    kind: TaskKind,
    edit: &PrEdit,
) -> Result<String, String> {
    if edit.is_empty() {
        return Err("nothing to change".to_owned());
    }
    require_title(edit)?;
    if kind == TaskKind::Issue
        && (!edit.add_reviewers.is_empty() || !edit.remove_reviewers.is_empty())
    {
        return Err("issues have no reviewers".to_owned());
    }
    let iid = if kind == TaskKind::PullRequest {
        resolve_mr_iid(cwd, selector).map_err(String::from)?
    } else {
        gitlab_issue_iid(selector)?
    };
    let owned = gitlab_edit_args(&iid, kind, edit);
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();
    run_glab(cwd, &args).map_err(String::from)?;
    Ok(format!("updated {iid}"))
}

/// The reaction words a host accepts, in the order the picker shows them (GitHub's vocabulary;
/// GitLab names are translated by [`gitlab_award_name`]).
pub const REACTIONS: [&str; 8] = [
    "THUMBS_UP",
    "THUMBS_DOWN",
    "LAUGH",
    "HOORAY",
    "CONFUSED",
    "HEART",
    "ROCKET",
    "EYES",
];

/// GitLab's emoji name for a reaction word.
pub fn gitlab_award_name(content: &str) -> Option<&'static str> {
    match content {
        "THUMBS_UP" => Some("thumbsup"),
        "THUMBS_DOWN" => Some("thumbsdown"),
        "LAUGH" => Some("laughing"),
        "HOORAY" => Some("tada"),
        "CONFUSED" => Some("confused"),
        "HEART" => Some("heart"),
        "ROCKET" => Some("rocket"),
        "EYES" => Some("eyes"),
        _ => None,
    }
}

/// The reaction word of a GitLab emoji name; names outside the picker stay as they are.
fn reaction_from_award(name: &str) -> String {
    REACTIONS
        .iter()
        .find(|word| gitlab_award_name(word) == Some(name))
        .map_or_else(|| name.to_owned(), |word| (*word).to_owned())
}

/// What a reaction goes to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReactTarget {
    pub kind: TaskKind,
    /// Number (GitHub) or IID (GitLab) of the request or issue.
    pub number: u64,
    /// Web address of the request, issue or comment.
    pub url: String,
    /// The comment's own id when known (GitHub node id, GitLab note id); empty for the request
    /// or issue itself.
    pub id: String,
}

const REACTABLE: &str = "...on Reactable{id reactionGroups{content viewerHasReacted}}";

/// The id of the reaction target in a `node`/`resource` answer, and whether the viewer already
/// reacted with `content`.
fn parse_reactable(json: &str, content: &str) -> Result<(String, bool), String> {
    let root: Value =
        serde_json::from_str(json).map_err(|err| format!("invalid gh api graphql JSON: {err}"))?;
    if let Some(first) = root
        .get("errors")
        .and_then(Value::as_array)
        .and_then(|errors| errors.first())
    {
        return Err(text_of(first, "message"));
    }
    let node = root
        .pointer("/data/node")
        .or_else(|| root.pointer("/data/resource"))
        .filter(|node| node.is_object())
        .ok_or_else(|| "this item cannot take reactions".to_owned())?;
    let id = text_of(node, "id");
    if id.is_empty() {
        return Err("this item cannot take reactions".to_owned());
    }
    let reacted = node
        .get("reactionGroups")
        .and_then(Value::as_array)
        .is_some_and(|groups| {
            groups.iter().any(|group| {
                group.get("content").and_then(Value::as_str) == Some(content)
                    && group.get("viewerHasReacted").and_then(Value::as_bool) == Some(true)
            })
        });
    Ok((id, reacted))
}

/// Toggle the viewer's reaction `content` on a GitHub target.
pub(super) fn github_react(
    cwd: &Path,
    target: &ReactTarget,
    content: &str,
) -> Result<String, String> {
    if !REACTIONS.contains(&content) {
        return Err(format!("unknown reaction '{content}'"));
    }
    let (query, field) = if !target.id.is_empty() {
        (
            format!("query=query($id:ID!){{node(id:$id){{{REACTABLE}}}}}"),
            format!("id={}", target.id),
        )
    } else if !target.url.is_empty() {
        (
            format!("query=query($url:URI!){{resource(url:$url){{{REACTABLE}}}}}"),
            format!("url={}", target.url),
        )
    } else {
        return Err("nothing to react to".to_owned());
    };
    let run = |args: &[&str]| run_cli("gh", args, Some(cwd), CLI_TIMEOUT, CLI_OUTPUT_CAP);
    let found = run(&["api", "graphql", "-f", &query, "-f", &field]).map_err(String::from)?;
    let (subject, reacted) = parse_reactable(&found, content)?;
    let verb = if reacted {
        "removeReaction"
    } else {
        "addReaction"
    };
    let mutation = format!(
        "query=mutation($id:ID!,$content:ReactionContent!){{{verb}(input:{{subjectId:$id,content:$content}}){{reaction{{content}}}}}}"
    );
    let id_field = format!("id={subject}");
    let content_field = format!("content={content}");
    let out = run(&[
        "api",
        "graphql",
        "-f",
        &mutation,
        "-f",
        &id_field,
        "-f",
        &content_field,
    ])
    .map_err(String::from)?;
    if let Ok(root) = serde_json::from_str::<Value>(&out)
        && let Some(first) = root
            .get("errors")
            .and_then(Value::as_array)
            .and_then(|errors| errors.first())
    {
        return Err(text_of(first, "message"));
    }
    Ok(if reacted {
        format!("removed {content}")
    } else {
        format!("reacted {content}")
    })
}

/// The id of the award `user` gave with emoji `name`, in a GitLab `award_emoji` list.
fn own_award(json: &str, name: &str, user: &str) -> Option<u64> {
    let value: Value = serde_json::from_str(json).ok()?;
    value.as_array()?.iter().find_map(|award| {
        let same_name = award.get("name").and_then(Value::as_str) == Some(name);
        let same_user = award.pointer("/user/username").and_then(Value::as_str) == Some(user);
        (same_name && same_user)
            .then(|| award.get("id").and_then(Value::as_u64))
            .flatten()
    })
}

/// Toggle the viewer's award emoji on a GitLab target.
pub(super) fn gitlab_react(
    cwd: &Path,
    target: &ReactTarget,
    content: &str,
) -> Result<String, String> {
    let name = gitlab_award_name(content).ok_or_else(|| format!("unknown reaction '{content}'"))?;
    let noun = if target.kind == TaskKind::PullRequest {
        "merge_requests"
    } else {
        "issues"
    };
    if target.number == 0 {
        return Err("nothing to react to".to_owned());
    }
    let mut base = format!("projects/:id/{noun}/{}", target.number);
    if !target.id.is_empty() {
        if !target.id.chars().all(|c| c.is_ascii_digit()) {
            return Err("invalid comment id".to_owned());
        }
        base.push_str(&format!("/notes/{}", target.id));
    }
    base.push_str("/award_emoji");
    let list_endpoint = format!("{base}?per_page=100");
    let list = run_glab(cwd, &["api", &list_endpoint]).map_err(String::from)?;
    let me = run_glab(cwd, &["api", "user"]).map_err(String::from)?;
    let user = serde_json::from_str::<Value>(&me)
        .ok()
        .and_then(|value| {
            value
                .get("username")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    if let Some(award) = own_award(&list, name, &user).filter(|_| !user.is_empty()) {
        let endpoint = format!("{base}/{award}");
        run_glab(cwd, &["api", "-X", "DELETE", &endpoint]).map_err(String::from)?;
        return Ok(format!("removed {content}"));
    }
    let field = format!("name={name}");
    run_glab(cwd, &["api", "-X", "POST", &base, "-f", &field]).map_err(String::from)?;
    Ok(format!("reacted {content}"))
}

/// The reaction selection shared by every reactable node of a GitHub reactions read.
const GITHUB_REACTION_FIELDS: &str = "url reactionGroups{content reactors{totalCount}} comments(first:100){nodes{url reactionGroups{content reactors{totalCount}}}}";

/// Reactions of the request or issue itself and of its comments, by web address.
fn parse_github_reactions(json: &str) -> Result<Vec<(String, Vec<Reaction>)>, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|err| format!("invalid gh api graphql JSON: {err}"))?;
    if let Some(first) = root
        .get("errors")
        .and_then(Value::as_array)
        .and_then(|errors| errors.first())
    {
        return Err(text_of(first, "message"));
    }
    let Some(subject) = root.pointer("/data/repository/issueOrPullRequest") else {
        return Err("unexpected gh api graphql JSON".to_owned());
    };
    let mut out = Vec::new();
    let mut push = |node: &Value| {
        let url = text_of(node, "url");
        let reactions = reactions_of(node.get("reactionGroups"));
        if !url.is_empty() && !reactions.is_empty() {
            out.push((url, reactions));
        }
    };
    push(subject);
    if let Some(comments) = subject.pointer("/comments/nodes").and_then(Value::as_array) {
        for comment in comments {
            push(comment);
        }
    }
    Ok(out)
}

/// The query that reads the reactions of a GitHub request or issue.
fn github_reactions_query() -> String {
    format!(
        "query($owner:String!,$name:String!,$number:Int!){{repository(owner:$owner,name:$name){{issueOrPullRequest(number:$number){{...on Issue{{{GITHUB_REACTION_FIELDS}}} ...on PullRequest{{{GITHUB_REACTION_FIELDS}}}}}}}}}"
    )
}

/// Read the reactions of GitHub request or issue `number`.
pub(super) fn github_reactions(
    cwd: &Path,
    number: u64,
) -> Result<Vec<(String, Vec<Reaction>)>, String> {
    let query = format!("query={}", github_reactions_query());
    let number_field = format!("number={number}");
    let out = run_cli(
        "gh",
        &[
            "api",
            "graphql",
            "-f",
            &query,
            "-F",
            "owner={owner}",
            "-F",
            "name={repo}",
            "-F",
            &number_field,
        ],
        Some(cwd),
        CLI_TIMEOUT,
        CLI_OUTPUT_CAP,
    )
    .map_err(String::from)?;
    parse_github_reactions(&out)
}

fn award_reactions(nodes: Option<&Value>) -> Vec<Reaction> {
    let mut counts: Vec<(String, u32)> = Vec::new();
    for name in nodes
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|node| node.get("name").and_then(Value::as_str))
    {
        let word = reaction_from_award(name);
        match counts.iter_mut().find(|(seen, _)| *seen == word) {
            Some((_, count)) => *count += 1,
            None => counts.push((word, 1)),
        }
    }
    counts
        .into_iter()
        .map(|(content, count)| Reaction { content, count })
        .collect()
}

/// Reactions of a GitLab request or issue and its notes, by web address (`<url>#note_<id>`).
fn parse_gitlab_reactions(
    json: &str,
    kind: TaskKind,
) -> Result<Vec<(String, Vec<Reaction>)>, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|err| format!("invalid glab graphql JSON: {err}"))?;
    if let Some(first) = root
        .get("errors")
        .and_then(Value::as_array)
        .and_then(|errors| errors.first())
    {
        return Err(text_of(first, "message"));
    }
    let field = if kind == TaskKind::PullRequest {
        "mergeRequest"
    } else {
        "issue"
    };
    let Some(subject) = root.pointer(&format!("/data/project/{field}")) else {
        return Err("unexpected glab graphql JSON".to_owned());
    };
    let url = text_of(subject, "webUrl");
    let mut out = Vec::new();
    let own = award_reactions(subject.pointer("/awardEmoji/nodes"));
    if !url.is_empty() && !own.is_empty() {
        out.push((url.clone(), own));
    }
    if let Some(notes) = subject.pointer("/notes/nodes").and_then(Value::as_array) {
        for note in notes {
            let id: String = text_of(note, "id")
                .chars()
                .rev()
                .take_while(char::is_ascii_digit)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let reactions = award_reactions(note.pointer("/awardEmoji/nodes"));
            if !url.is_empty() && !id.is_empty() && !reactions.is_empty() {
                out.push((format!("{url}#note_{id}"), reactions));
            }
        }
    }
    Ok(out)
}

/// Whether `path` can sit inside a GraphQL string literal as a project path.
fn plain_project_path(path: &str) -> bool {
    !path.is_empty()
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
}

/// Read the reactions of GitLab merge request or issue `number`.
pub(super) fn gitlab_reactions(
    cwd: &Path,
    kind: TaskKind,
    number: u64,
) -> Result<Vec<(String, Vec<Reaction>)>, String> {
    let remote = detect_remote(cwd).ok_or_else(|| "no repository remote".to_owned())?;
    let path = remote.project_path();
    if !plain_project_path(&path) {
        return Err("unsupported project path".to_owned());
    }
    let query = format!("query={}", gitlab_reactions_query(&path, kind, number));
    let out = run_glab(cwd, &["api", "graphql", "-f", &query]).map_err(String::from)?;
    parse_gitlab_reactions(&out, kind)
}

/// The query that reads the award emoji of a GitLab merge request or issue and its notes.
fn gitlab_reactions_query(path: &str, kind: TaskKind, number: u64) -> String {
    let field = if kind == TaskKind::PullRequest {
        "mergeRequest"
    } else {
        "issue"
    };
    format!(
        "{{project(fullPath:\"{path}\"){{{field}(iid:\"{number}\"){{webUrl awardEmoji{{nodes{{name}}}} notes(first:100){{nodes{{id awardEmoji{{nodes{{name}}}}}}}}}}}}}}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn names_split_trim_and_drop_repeats() {
        assert_eq!(
            parse_names(" bug, Docs\n  bug ,, good first issue"),
            list(&["bug", "Docs", "good first issue"])
        );
        assert_eq!(parse_people("@ana, @Bo  cy"), list(&["ana", "Bo", "cy"]));
    }

    #[test]
    fn diff_names_adds_and_removes_ignoring_case() {
        let (add, remove) = diff_names(&list(&["bug", "Docs"]), &list(&["BUG", "perf"]));
        assert_eq!(add, list(&["perf"]));
        assert_eq!(remove, list(&["Docs"]));
    }

    #[test]
    fn github_args_carry_every_change() {
        let edit = PrEdit {
            title: Some(" New title ".to_owned()),
            body: Some("- item\nsecond".to_owned()),
            add_labels: list(&["bug"]),
            remove_labels: list(&["old"]),
            add_assignees: list(&["ana"]),
            add_reviewers: list(&["bo"]),
            remove_reviewers: list(&["cy"]),
            ..PrEdit::default()
        };
        assert_eq!(
            github_edit_args("7", TaskKind::PullRequest, &edit),
            list(&[
                "pr",
                "edit",
                "7",
                "--title=New title",
                "--body=- item\nsecond",
                "--add-label=bug",
                "--remove-label=old",
                "--add-assignee=ana",
                "--add-reviewer=bo",
                "--remove-reviewer=cy",
            ])
        );
        let issue = PrEdit {
            add_labels: list(&["x"]),
            ..PrEdit::default()
        };
        assert_eq!(
            github_edit_args("9", TaskKind::Issue, &issue),
            list(&["issue", "edit", "9", "--add-label=x"])
        );
    }

    #[test]
    fn gitlab_args_prefix_people_and_guard_a_lone_dash() {
        let edit = PrEdit {
            title: Some("T".to_owned()),
            body: Some("-".to_owned()),
            add_labels: list(&["a"]),
            remove_labels: list(&["b"]),
            add_assignees: list(&["ana"]),
            remove_assignees: list(&["bo"]),
            add_reviewers: list(&["cy"]),
            ..PrEdit::default()
        };
        assert_eq!(
            gitlab_edit_args("3", TaskKind::PullRequest, &edit),
            list(&[
                "mr",
                "update",
                "3",
                "--title=T",
                "--description=- ",
                "--label=a",
                "--unlabel=b",
                "--assignee=+ana",
                "--assignee=-bo",
                "--reviewer=+cy",
            ])
        );
    }

    #[test]
    fn empty_edit_and_blank_title_are_refused() {
        assert!(PrEdit::default().is_empty());
        let blank = PrEdit {
            title: Some("  ".to_owned()),
            ..PrEdit::default()
        };
        assert!(require_title(&blank).is_err());
        assert_eq!(
            gitlab_issue_iid("https://h/g/p/-/issues/12/"),
            Ok("12".to_owned())
        );
        assert!(gitlab_issue_iid("abc").is_err());
    }

    #[test]
    fn reactable_answer_tells_whether_the_viewer_reacted() {
        let json = r#"{"data":{"resource":{"id":"X1","reactionGroups":[
            {"content":"HEART","viewerHasReacted":true},
            {"content":"EYES","viewerHasReacted":false}]}}}"#;
        assert_eq!(parse_reactable(json, "HEART"), Ok(("X1".to_owned(), true)));
        assert_eq!(parse_reactable(json, "EYES"), Ok(("X1".to_owned(), false)));
        assert!(parse_reactable(r#"{"data":{"node":null}}"#, "HEART").is_err());
        assert!(parse_reactable(r#"{"errors":[{"message":"nope"}]}"#, "HEART").is_err());
    }

    #[test]
    fn github_reactions_cover_the_request_and_its_comments() {
        let json = r#"{"data":{"repository":{"issueOrPullRequest":{
            "url":"https://h/o/r/pull/1",
            "reactionGroups":[{"content":"HEART","reactors":{"totalCount":2}},
                              {"content":"EYES","reactors":{"totalCount":0}}],
            "comments":{"nodes":[
              {"url":"https://h/o/r/pull/1#issuecomment-5",
               "reactionGroups":[{"content":"ROCKET","reactors":{"totalCount":1}}]},
              {"url":"https://h/o/r/pull/1#issuecomment-6","reactionGroups":[]}]}}}}}"#;
        let found = parse_github_reactions(json).unwrap_or_default();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, "https://h/o/r/pull/1");
        assert_eq!(
            found[0].1,
            vec![Reaction {
                content: "HEART".to_owned(),
                count: 2
            }]
        );
        assert_eq!(found[1].0, "https://h/o/r/pull/1#issuecomment-5");
    }

    #[test]
    fn gitlab_reactions_count_names_and_key_notes_by_anchor() {
        let json = r#"{"data":{"project":{"mergeRequest":{
            "webUrl":"https://h/g/p/-/merge_requests/4",
            "awardEmoji":{"nodes":[{"name":"thumbsup"},{"name":"thumbsup"},{"name":"tada"}]},
            "notes":{"nodes":[
              {"id":"gid://gitlab/Note/77","awardEmoji":{"nodes":[{"name":"custom"}]}},
              {"id":"gid://gitlab/Note/78","awardEmoji":{"nodes":[]}}]}}}}}"#;
        let found = parse_gitlab_reactions(json, TaskKind::PullRequest).unwrap_or_default();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, "https://h/g/p/-/merge_requests/4");
        assert_eq!(found[0].1[0].content, "THUMBS_UP");
        assert_eq!(found[0].1[0].count, 2);
        assert_eq!(found[0].1[1].content, "HOORAY");
        assert_eq!(found[1].0, "https://h/g/p/-/merge_requests/4#note_77");
        assert_eq!(found[1].1[0].content, "custom");
    }

    #[test]
    fn own_award_matches_name_and_user() {
        let json = r#"[{"id":5,"name":"heart","user":{"username":"ana"}},
                       {"id":6,"name":"heart","user":{"username":"bo"}}]"#;
        assert_eq!(own_award(json, "heart", "bo"), Some(6));
        assert_eq!(own_award(json, "heart", "cy"), None);
        assert_eq!(own_award(json, "eyes", "bo"), None);
    }

    #[test]
    fn reaction_words_round_trip_through_gitlab_names() {
        for word in REACTIONS {
            let name = gitlab_award_name(word).unwrap_or("");
            assert_eq!(reaction_from_award(name), word);
        }
        assert_eq!(gitlab_award_name("NOPE"), None);
    }

    fn balanced(text: &str) -> bool {
        let mut depth = 0_i32;
        for c in text.chars() {
            match c {
                '{' | '(' => depth += 1,
                '}' | ')' => depth -= 1,
                _ => {}
            }
            if depth < 0 {
                return false;
            }
        }
        depth == 0
    }

    #[test]
    fn graphql_documents_are_balanced_and_name_what_they_read() {
        let github = github_reactions_query();
        assert!(balanced(&github), "{github}");
        assert!(github.contains("...on Issue{url reactionGroups"));
        assert!(github.contains("...on PullRequest{url reactionGroups"));
        let gitlab = gitlab_reactions_query("g/p", TaskKind::PullRequest, 4);
        assert!(balanced(&gitlab), "{gitlab}");
        assert!(gitlab.contains("project(fullPath:\"g/p\"){mergeRequest(iid:\"4\"){webUrl"));
        let issue = gitlab_reactions_query("g/p", TaskKind::Issue, 9);
        assert!(issue.contains("{issue(iid:\"9\")"), "{issue}");
        let reactable = format!("query($id:ID!){{node(id:$id){{{REACTABLE}}}}}");
        assert!(balanced(&reactable), "{reactable}");
        assert!(reactable.starts_with("query($id:ID!){node(id:$id){...on Reactable{"));
    }

    #[test]
    fn project_paths_stay_inside_a_graphql_literal() {
        assert!(plain_project_path("group/sub.group/my-repo_1"));
        assert!(!plain_project_path("a\"b"));
        assert!(!plain_project_path(""));
    }
}
