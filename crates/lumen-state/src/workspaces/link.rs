//! Linking an issue or pull request from the forge as the starting point of a new workspace:
//! parse the selector, read the item through the forge CLI, and derive the branch name,
//! worktree name, base branch and prompt that fill the dialog.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use lumen_core::jobs::Job;
use lumen_core::proc::{CaptureLimits, WaitOutcome};
use lumen_integrations::forge::{ForgeKind, detect_remote};
use serde_json::Value;

use crate::State;

/// Longest body snippet put into the prefilled prompt.
const MAX_BODY_CHARS: usize = 1_200;
const MAX_TITLE_CHARS: usize = 180;
const MAX_SLUG_CHARS: usize = 36;
const MAX_NAME_CHARS: usize = 48;
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_LOOKUP_BYTES: usize = 256 * 1024;

/// What a linked forge item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Issue,
    PullRequest,
}

/// One issue or pull request read from the forge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedItem {
    pub kind: LinkKind,
    pub number: u64,
    pub title: String,
    pub body: String,
    pub url: String,
    pub head_ref: String,
    pub base_ref: String,
    pub state: String,
}

/// A selector the user typed, resolved to the argument passed to the forge CLI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LinkQuery {
    /// Number, URL or column selector the CLI accepts.
    pub target: String,
    pub number: Option<u64>,
    pub kind: Option<LinkKind>,
}

fn digits(value: &str) -> Option<u64> {
    (!value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}

/// Parse `#42`, `!42`, `42`, a forge URL and `owner/repo#42` into a lookup query.
///
/// # Errors
///
/// Returns a short sentence when the text is not an issue or pull request selector.
pub(crate) fn parse_selector(raw: &str) -> Result<LinkQuery, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("Enter an issue or pull request number or URL".to_owned());
    }
    if raw.contains("://") {
        let path = raw
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(raw)
            .split(['?', '#'])
            .next()
            .unwrap_or(raw);
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        for (index, part) in parts.iter().enumerate() {
            let kind = match *part {
                "pull" | "pulls" | "merge_requests" => Some(LinkKind::PullRequest),
                "issues" => Some(LinkKind::Issue),
                _ => None,
            };
            if let Some(kind) = kind
                && let Some(number) = parts.get(index + 1).and_then(|part| digits(part))
            {
                return Ok(LinkQuery {
                    target: format!("#{number}"),
                    number: Some(number),
                    kind: Some(kind),
                });
            }
        }
        return Err("The URL does not name an issue or pull request".to_owned());
    }
    if let Some(number) = raw.strip_prefix('!').and_then(digits) {
        return Ok(LinkQuery {
            target: number.to_string(),
            number: Some(number),
            kind: Some(LinkKind::PullRequest),
        });
    }
    if let Some(number) = raw.strip_prefix('#').and_then(digits) {
        return Ok(LinkQuery {
            target: number.to_string(),
            number: Some(number),
            kind: None,
        });
    }
    if let Some(number) = digits(raw) {
        return Ok(LinkQuery {
            target: number.to_string(),
            number: Some(number),
            kind: None,
        });
    }
    if let Some((_, tail)) = raw.rsplit_once('#')
        && let Some(number) = digits(tail)
    {
        return Ok(LinkQuery {
            target: number.to_string(),
            number: Some(number),
            kind: None,
        });
    }
    Err("Use an issue or pull request number (#42), a URL, or owner/repo#42".to_owned())
}

fn text_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn number_field(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(|v| match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => digits(s.trim()),
        _ => None,
    })
}

fn str_value(value: &str) -> String {
    if value.chars().count() > MAX_TITLE_CHARS {
        value.chars().take(MAX_TITLE_CHARS).collect()
    } else {
        value.to_owned()
    }
}

/// Read one pull request payload (GitHub or GitLab JSON shape).
fn parse_pr_json(
    value: &Value,
    fallback_number: Option<u64>,
    gitlab: bool,
) -> Result<LinkedItem, String> {
    if !value.is_object() {
        return Err("the forge returned no pull request JSON".to_owned());
    }
    let number = number_field(value, "number")
        .or_else(|| number_field(value, "iid"))
        .or(fallback_number)
        .ok_or_else(|| "the pull request JSON has no number".to_owned())?;
    let title = text_field(value, "title");
    let url = {
        let web = text_field(value, "url");
        if web.is_empty() {
            let raw = text_field(value, "web_url");
            if raw.is_empty() {
                text_field(value, "html_url")
            } else {
                raw
            }
        } else {
            web
        }
    };
    let head_ref = if gitlab {
        text_field(value, "source_branch")
    } else {
        text_field(value, "headRefName")
    };
    let base_ref = if gitlab {
        text_field(value, "target_branch")
    } else {
        text_field(value, "baseRefName")
    };
    let body = if gitlab {
        text_field(value, "description")
    } else {
        text_field(value, "body")
    };
    Ok(LinkedItem {
        kind: LinkKind::PullRequest,
        number,
        title: str_value(&title),
        body: trim_body(&body),
        url,
        head_ref,
        base_ref,
        state: text_field(value, "state").to_ascii_lowercase(),
    })
}

/// Read one issue payload (GitHub or GitLab JSON shape).
fn parse_issue_json(
    value: &Value,
    fallback_number: Option<u64>,
    gitlab: bool,
) -> Result<LinkedItem, String> {
    if !value.is_object() {
        return Err("the forge returned no issue JSON".to_owned());
    }
    let number = number_field(value, "number")
        .or_else(|| number_field(value, "iid"))
        .or(fallback_number)
        .ok_or_else(|| "the issue JSON has no number".to_owned())?;
    let title = text_field(value, "title");
    let url = {
        let web = text_field(value, "url");
        if web.is_empty() {
            let raw = text_field(value, "web_url");
            if raw.is_empty() {
                text_field(value, "html_url")
            } else {
                raw
            }
        } else {
            web
        }
    };
    let body = if gitlab {
        text_field(value, "description")
    } else {
        text_field(value, "body")
    };
    Ok(LinkedItem {
        kind: LinkKind::Issue,
        number,
        title: str_value(&title),
        body: trim_body(&body),
        url,
        head_ref: String::new(),
        base_ref: String::new(),
        state: text_field(value, "state").to_ascii_lowercase(),
    })
}

fn trim_body(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.chars().count() > MAX_BODY_CHARS {
        let cut: String = trimmed.chars().take(MAX_BODY_CHARS).collect();
        format!("{}…", cut.trim_end())
    } else {
        trimmed.to_owned()
    }
}

fn slugify(title: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !slug.is_empty() {
            slug.push('-');
            dash = true;
        }
        if slug.len() >= MAX_SLUG_CHARS {
            break;
        }
    }
    slug.trim_matches('-').to_owned()
}

fn run_program(program: &str, args: &[&str], root: &Path) -> Result<Value, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    lumen_core::git::clear_location_env(&mut command);
    let mut child = command
        .spawn()
        .map_err(|err| format!("could not run {program}: {err}"))?;
    let captured = lumen_core::proc::capture(
        &mut child,
        CaptureLimits {
            timeout: LOOKUP_TIMEOUT,
            max_bytes: MAX_LOOKUP_BYTES,
            grace: Duration::from_millis(200),
            timeout_grace: Duration::from_millis(200),
        },
    );
    #[cfg(unix)]
    if let Ok(pgid) = i32::try_from(child.id()) {
        lumen_core::proc::kill_groups(&[pgid]);
    }
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() => {
            let text = String::from_utf8_lossy(&captured.stdout);
            serde_json::from_str::<Value>(text.trim())
                .map_err(|err| format!("invalid {program} JSON: {err}"))
        }
        WaitOutcome::Exited(status) => {
            let err = String::from_utf8_lossy(&captured.stderr);
            let first = err
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("the forge CLI failed");
            Err(format!(
                "{program} exited {}: {}",
                status.code().unwrap_or(-1),
                first
            ))
        }
        WaitOutcome::TimedOut => Err(format!(
            "{program} timed out after {}s",
            LOOKUP_TIMEOUT.as_secs()
        )),
        WaitOutcome::Failed(err) => Err(format!("could not wait for {program}: {err}")),
    }
}

fn github_pr(program: &str, query: &LinkQuery, root: &Path) -> Result<Value, String> {
    run_program(
        program,
        &[
            "pr",
            "view",
            &query.target,
            "--json",
            "number,title,body,url,headRefName,baseRefName,state",
        ],
        root,
    )
}

fn github_issue(program: &str, query: &LinkQuery, root: &Path) -> Result<Value, String> {
    run_program(
        program,
        &[
            "issue",
            "view",
            &query.target,
            "--json",
            "number,title,body,url,state",
        ],
        root,
    )
}

fn project_endpoint(root: &Path, suffix: &str) -> Result<String, String> {
    let remote =
        detect_remote(root).ok_or_else(|| "No remote to identify the forge project".to_owned())?;
    let project = remote.project_path();
    if project.is_empty() {
        return Err("The remote does not name a forge project".to_owned());
    }
    let encoded = project.replace('/', "%2F");
    Ok(format!("projects/{encoded}/{suffix}"))
}

fn gitlab_item(
    program: &str,
    query: &LinkQuery,
    kind: LinkKind,
    root: &Path,
) -> Result<Value, String> {
    let number = query
        .number
        .ok_or_else(|| "Enter a GitLab merge request or issue number".to_owned())?;
    let suffix = match kind {
        LinkKind::PullRequest => format!("merge_requests/{number}"),
        LinkKind::Issue => format!("issues/{number}"),
    };
    let endpoint = project_endpoint(root, &suffix)?;
    run_program(program, &["api", &endpoint], root)
}

/// Look up one issue or pull request through `program` (the forge CLI) without requiring a
/// network-independent environment.
///
/// # Errors
///
/// Returns the forge CLI's or JSON parser's message.
pub(crate) fn fetch_with_program(
    root: &Path,
    program: &str,
    kind: ForgeKind,
    query: &LinkQuery,
) -> Result<LinkedItem, String> {
    let gitlab = kind == ForgeKind::GitLab;
    let mut last_error = String::new();
    let wants_pr = query.kind != Some(LinkKind::Issue);
    let wants_issue = query.kind != Some(LinkKind::PullRequest);
    if wants_pr {
        let parsed = if gitlab {
            gitlab_item(program, query, LinkKind::PullRequest, root)
        } else {
            github_pr(program, query, root)
        };
        match parsed.and_then(|value| parse_pr_json(&value, query.number, gitlab)) {
            Ok(item) if query.number.is_none_or(|number| item.number == number) => return Ok(item),
            Ok(item) => {
                last_error = format!(
                    "the forge returned #{} for a lookup of #{}",
                    item.number,
                    query.number.unwrap_or(item.number)
                );
            }
            Err(err) => last_error = err,
        }
    }
    if wants_issue {
        let parsed = if gitlab {
            gitlab_item(program, query, LinkKind::Issue, root)
        } else {
            github_issue(program, query, root)
        };
        match parsed.and_then(|value| parse_issue_json(&value, query.number, gitlab)) {
            Ok(item) if query.number.is_none_or(|number| item.number == number) => return Ok(item),
            Ok(item) => {
                if last_error.is_empty() {
                    last_error = format!(
                        "the forge returned #{} for a lookup of #{}",
                        item.number,
                        query.number.unwrap_or(item.number)
                    );
                }
            }
            Err(err) => {
                if last_error.is_empty() {
                    last_error = err;
                }
            }
        }
    }
    Err(last_error)
}

/// Resolve the selector against the forge of the repository at `root`.
///
/// # Errors
///
/// Returns a short message for the dialog.
pub(crate) fn fetch_link(root: &Path, raw: &str) -> Result<LinkedItem, String> {
    let query = parse_selector(raw)?;
    let remote = detect_remote(root);
    let kind = remote
        .as_ref()
        .map_or(ForgeKind::GitHub, |remote| remote.kind);
    let program = match kind {
        ForgeKind::GitHub => "gh",
        ForgeKind::GitLab => "glab",
        other => {
            return Err(format!(
                "{} remotes cannot be linked yet; use a GitHub or GitLab repository",
                other.label()
            ));
        }
    };
    fetch_with_program(root, program, kind, &query)
}

impl LinkedItem {
    /// Branch the new worktree checks out: the PR head branch when it is a valid ref, else a new
    /// branch named after the item.
    #[must_use]
    pub fn branch_name(&self) -> String {
        if self.kind == LinkKind::PullRequest
            && !self.head_ref.is_empty()
            && lumen_workspace::worktree::validate_branch_name(&self.head_ref).is_ok()
        {
            return self.head_ref.clone();
        }
        format!("wt/{}", self.worktree_name())
    }

    /// Directory suffix and name field: `issue-42-login-redirect` or `pr-7-login-redirect`.
    #[must_use]
    pub fn worktree_name(&self) -> String {
        let prefix = match self.kind {
            LinkKind::Issue => "issue",
            LinkKind::PullRequest => "pr",
        };
        let slug = slugify(&self.title);
        let mut name = if slug.is_empty() {
            format!("{prefix}-{}", self.number)
        } else {
            format!("{prefix}-{}-{slug}", self.number)
        };
        if name.len() > MAX_NAME_CHARS {
            name.truncate(MAX_NAME_CHARS);
            while name.ends_with('-') {
                name.pop();
            }
        }
        name
    }

    /// Short label for the dialog (`Issue #42 · Login redirect`).
    #[must_use]
    pub fn label(&self) -> String {
        let noun = match self.kind {
            LinkKind::Issue => "Issue",
            LinkKind::PullRequest => "Pull request",
        };
        if self.title.is_empty() {
            format!("{noun} #{}", self.number)
        } else {
            format!("{noun} #{} · {}", self.number, self.title)
        }
    }

    /// The prompt prefilled into the dialog for this item.
    #[must_use]
    pub fn prompt_text(&self) -> String {
        let title = str_value(self.title.trim());
        let mut out = match self.kind {
            LinkKind::Issue => format!("Resolve issue #{}: {title}", self.number),
            LinkKind::PullRequest => {
                format!("Review pull request #{}: {title}", self.number)
            }
        };
        if !self.url.is_empty() {
            out.push('\n');
            out.extend(self.url.chars().take(240));
        }
        let body = trim_body(&self.body);
        if !body.is_empty() {
            out.push_str("\n\n");
            out.push_str(&body);
        }
        out
    }
}

impl State {
    /// Start looking up the typed issue or pull request on a worker.
    pub fn new_workspace_lookup_link(&mut self) {
        let Some(root) = self.nav.create.root().cloned() else {
            return;
        };
        if self.nav.create.link_job.is_some() {
            return;
        }
        let raw = self.nav.create.link.text().trim().to_owned();
        if raw.is_empty() {
            self.nav.create.link_error =
                Some("Enter an issue or pull request number or URL".to_owned());
            return;
        }
        // Reject a malformed selector before spawning a worker.
        if let Err(err) = parse_selector(&raw) {
            self.nav.create.link_error = Some(err);
            return;
        }
        self.nav.create.link_error = None;
        self.nav.create.linked = None;
        self.nav.create.branch = None;
        self.nav.create.link_job = Some(Job::spawn(move || fetch_link(&root, &raw)));
    }

    /// Apply a linked forge item to the open dialog: name, branch, base and prompt.
    pub(crate) fn apply_linked_item(&mut self, item: LinkedItem) {
        let create = &mut self.nav.create;
        let name_empty = create.name.text().trim().is_empty();
        if name_empty {
            create.name.set_text(&item.worktree_name());
            create.name.move_doc_end(false);
            create.branch = Some(item.branch_name());
        }
        if !item.base_ref.is_empty() {
            create.base.set_text(&item.base_ref);
            create.base.move_doc_end(false);
            create.base_touched = true;
        }
        if create.prompt.text().trim().is_empty() {
            create.prompt.set_text(&item.prompt_text());
            create.prompt.move_doc_end(false);
        }
        create.link_error = None;
        create.linked = Some(item);
        self.create_revalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_parse_numbers_urls_and_repo_refs() {
        assert_eq!(
            parse_selector("#42"),
            Ok(LinkQuery {
                target: "42".into(),
                number: Some(42),
                kind: None
            })
        );
        assert_eq!(
            parse_selector("!7"),
            Ok(LinkQuery {
                target: "7".into(),
                number: Some(7),
                kind: Some(LinkKind::PullRequest)
            })
        );
        assert_eq!(
            parse_selector("https://github.test/team/app/pull/12"),
            Ok(LinkQuery {
                target: "#12".into(),
                number: Some(12),
                kind: Some(LinkKind::PullRequest)
            })
        );
        assert_eq!(
            parse_selector("https://gitlab.test/team/app/-/issues/9#note"),
            Ok(LinkQuery {
                target: "#9".into(),
                number: Some(9),
                kind: Some(LinkKind::Issue)
            })
        );
        assert_eq!(
            parse_selector("team/app#5"),
            Ok(LinkQuery {
                target: "5".into(),
                number: Some(5),
                kind: None
            })
        );
        for bad in ["", "hello", "https://github.test/team/app"] {
            assert!(parse_selector(bad).is_err(), "{bad:?} must fail");
        }
    }

    #[test]
    fn linked_items_derive_branch_name_prompt_and_label() {
        let issue = LinkedItem {
            kind: LinkKind::Issue,
            number: 42,
            title: "Login redirect fails after sign-in".into(),
            body: "Steps to reproduce".into(),
            url: "https://github.test/team/app/issues/42".into(),
            head_ref: String::new(),
            base_ref: String::new(),
            state: "open".into(),
        };
        assert_eq!(
            issue.worktree_name(),
            "issue-42-login-redirect-fails-after-sign-in"
        );
        assert_eq!(
            issue.branch_name(),
            "wt/issue-42-login-redirect-fails-after-sign-in"
        );
        assert!(issue.label().starts_with("Issue #42 · Login"));
        let prompt = issue.prompt_text();
        assert!(prompt.starts_with("Resolve issue #42: Login redirect"));
        assert!(prompt.contains("https://github.test/team/app/issues/42"));
        assert!(prompt.contains("Steps to reproduce"));

        let pr = LinkedItem {
            kind: LinkKind::PullRequest,
            number: 7,
            title: "Add dark theme".into(),
            body: String::new(),
            url: "https://github.test/team/app/pull/7".into(),
            head_ref: "feature/dark".into(),
            base_ref: "main".into(),
            state: "open".into(),
        };
        assert_eq!(pr.branch_name(), "feature/dark");
        assert_eq!(pr.worktree_name(), "pr-7-add-dark-theme");
        assert!(pr.prompt_text().starts_with("Review pull request #7"));
        assert!(pr.prompt_text().contains("Add dark theme"));

        let long = LinkedItem {
            title: "x".repeat(400),
            body: "y".repeat(3000),
            ..issue
        };
        assert!(long.prompt_text().chars().count() < 2_000);
        assert!(long.worktree_name().len() <= MAX_NAME_CHARS);
    }

    #[test]
    fn json_payloads_parse_both_forge_shapes() {
        let gh: Value = serde_json::from_str(
            r#"{"number":5,"title":"Fix build","body":"Details","url":"https://github.test/team/app/pull/5","headRefName":"fix/build","baseRefName":"main","state":"OPEN"}"#,
        )
        .unwrap_or(Value::Null);
        let item = parse_pr_json(&gh, None, false).expect("github pr");
        assert_eq!(
            (
                item.kind,
                item.number,
                item.head_ref.as_str(),
                item.base_ref.as_str()
            ),
            (LinkKind::PullRequest, 5, "fix/build", "main")
        );
        let gl: Value = serde_json::from_str(
            r#"{"iid":8,"title":"Issue title","description":"Long text","web_url":"https://gitlab.test/team/app/-/issues/8","state":"opened"}"#,
        )
        .unwrap_or(Value::Null);
        let item = parse_issue_json(&gl, None, true).expect("gitlab issue");
        assert_eq!(
            (
                item.kind,
                item.number,
                item.url.as_str(),
                item.body.as_str()
            ),
            (
                LinkKind::Issue,
                8,
                "https://gitlab.test/team/app/-/issues/8",
                "Long text"
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn fetch_with_program_reads_a_pr_then_falls_back_to_an_issue() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-link", "link").canonical();
        let root = dir.join("repo");
        assert!(fs::create_dir_all(&root).is_ok());
        let script = dir.join("gh-stub");
        let body = r#"#!/bin/sh
if [ "$1" = "pr" ]; then
  echo '{"number":12,"title":"New login","body":"Body text","url":"https://github.test/team/app/pull/12","headRefName":"login/new","baseRefName":"main","state":"OPEN"}'
  exit 0
fi
if [ "$1" = "issue" ]; then
  if [ "$3" = "13" ]; then
    echo '{"number":13,"title":"Broken link","body":"Repro","url":"https://github.test/team/app/issues/13","state":"OPEN"}'
    exit 0
  fi
  echo "no such issue" >&2
  exit 1
fi
exit 1
"#;
        assert!(fs::write(&script, body).is_ok());
        assert!(fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).is_ok());
        let program = script.to_string_lossy().into_owned();
        let query = parse_selector("#12").expect("query");
        let item = fetch_with_program(&root, &program, ForgeKind::GitHub, &query).expect("pr");
        assert_eq!(item.kind, LinkKind::PullRequest);
        assert_eq!(item.head_ref, "login/new");
        let query = parse_selector("#13").expect("query");
        let item = fetch_with_program(&root, &program, ForgeKind::GitHub, &query).expect("issue");
        assert_eq!(item.kind, LinkKind::Issue);
        assert_eq!(item.title, "Broken link");
        let query = parse_selector("#14").expect("query");
        assert!(fetch_with_program(&root, &program, ForgeKind::GitHub, &query).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
