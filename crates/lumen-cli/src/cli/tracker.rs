//! `lumen linear` and `lumen jira`: the tracker clients of Settings > Integrations.

use lumen_integrations::forge::{self, IssueItem};
use serde_json::{Value, json};

use super::groups::{Out, needed};
use super::{invalid_argument, spec};
use crate::error::CliError;

const DEFAULT_LIMIT: usize = 20;

fn remote(err: String) -> CliError {
    CliError::coded("unavailable", err)
}

fn key_of<'a>(parsed: &'a spec::Parsed, what: &str) -> Result<&'a str, CliError> {
    parsed
        .positionals
        .first()
        .map(String::as_str)
        .ok_or_else(|| invalid_argument(format!("{what} requires an issue key")))
}

fn configured(source: &str) -> bool {
    if source == "linear" {
        forge::linear_configured()
    } else {
        forge::jira_configured()
    }
}

fn print_issues(out: Out, issues: &[IssueItem]) -> Result<i32, CliError> {
    out.emit(&json!({"issues": issues}), || {
        if issues.is_empty() {
            println!("no issues");
        }
        for issue in issues {
            println!(
                "{}  [{}]  {}  {}",
                issue.id, issue.state, issue.title, issue.url
            );
        }
    })
}

pub(super) fn run(
    source: &str,
    words: &[&str],
    parsed: &spec::Parsed,
    out: Out,
) -> Result<i32, CliError> {
    match words {
        ["status"] => {
            if !configured(source) {
                return Err(remote(format!(
                    "{source} is not connected: add it under Settings > Integrations"
                )));
            }
            out.emit(&json!({"connected": true}), || {
                println!("{source}: connected")
            })
        }
        ["list" | "search"] => {
            let query = parsed.positionals.join(" ");
            if words == ["search"] && query.is_empty() {
                return Err(invalid_argument(format!(
                    "{source} search requires a query"
                )));
            }
            let limit = match parsed.value("--limit") {
                Some(text) => text
                    .parse()
                    .map_err(|_| invalid_argument("--limit expects a number"))?,
                None => DEFAULT_LIMIT,
            };
            let issues = if source == "linear" {
                forge::linear_issues(&query, limit)
            } else {
                forge::jira_issues(&query, limit)
            }
            .map_err(remote)?;
            print_issues(out, &issues)
        }
        ["issue"] => {
            let key = key_of(parsed, "issue")?;
            let issue = forge::tracker_issue(source, key).map_err(remote)?;
            let detail = issue.detail;
            let comments: Vec<Value> = detail
                .comments
                .iter()
                .map(|c| json!({"author": c.author, "body": c.body, "created": c.created_at}))
                .collect();
            let statuses: Vec<&str> = issue.moves.iter().map(|m| m.name.as_str()).collect();
            let doc = json!({
                "title": detail.pr.title, "state": detail.pr.state, "url": detail.pr.url,
                "body": detail.body, "comments": comments, "statuses": statuses,
            });
            out.emit(&doc, || {
                println!(
                    "{}  [{}]\n{}",
                    detail.pr.title, detail.pr.state, detail.pr.url
                );
                println!("\n{}", detail.body);
                for comment in &detail.comments {
                    println!("\n{}: {}", comment.author, comment.body);
                }
            })
        }
        ["create"] => {
            let title = needed(parsed, "--title", "create")?;
            let description = parsed.value("--description").unwrap_or("");
            let item = if source == "linear" {
                forge::linear_create_issue(title, description, parsed.value("--team").unwrap_or(""))
            } else {
                forge::jira_create_issue(
                    needed(parsed, "--project", "jira create")?,
                    title,
                    description,
                    parsed.value("--type").unwrap_or("Task"),
                )
            }
            .map_err(remote)?;
            out.emit(&json!({"issue": item}), || {
                println!("created {}  {}", item.id, item.url);
            })
        }
        ["comment", "add"] => {
            let key = key_of(parsed, "comment add")?;
            let body = needed(parsed, "--body", "comment add")?;
            forge::tracker_comment(source, key, body).map_err(remote)?;
            out.emit(&json!({"commented": key}), || {
                println!("commented on {key}")
            })
        }
        ["status", "set"] => {
            let key = key_of(parsed, "status set")?;
            let wanted = needed(parsed, "--state", "status set")?;
            let issue = forge::tracker_issue(source, key).map_err(remote)?;
            let Some(target) = issue
                .moves
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case(wanted))
            else {
                let names: Vec<&str> = issue.moves.iter().map(|m| m.name.as_str()).collect();
                return Err(CliError::coded(
                    "not_found",
                    format!(
                        "{key} cannot move to '{wanted}'; available: {}",
                        names.join(", ")
                    ),
                ));
            };
            forge::tracker_move(source, key, &target.id).map_err(remote)?;
            out.emit(&json!({"issue": key, "state": target.name}), || {
                println!("{key} is now {}", target.name);
            })
        }
        _ => Err(invalid_argument(format!(
            "unknown {source} command '{}'",
            words.join(" ")
        ))),
    }
}
