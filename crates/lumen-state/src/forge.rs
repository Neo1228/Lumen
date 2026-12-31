//! GitHub, Linear and Jira commands.

use crate::git::secrets::{self, StopKind, Warnings};
use lumen_common::secrets::outgoing::Scan;
use lumen_common::secrets::scan::Leak;
use lumen_git::GitError;
use std::path::Path;

use crate::State;
use crate::status::StatusMessage;
use crate::util::split_tokens;
use lumen_integrations::forge::{
    CheckItem, ForgeRemote, MergeMethod, ReviewVerdict, detect_remote, forge_for_cwd,
    format_issue_list, format_pr_list,
};

/// Split `"<sub> <args>"` into the subcommand and its trimmed argument tail.
fn split_subcommand(rest: &str) -> (&str, &str) {
    let trimmed = rest.trim();
    trimmed
        .split_once(char::is_whitespace)
        .map(|(a, b)| (a, b.trim()))
        .unwrap_or((trimmed, ""))
}

/// Tokens after the positional arguments of a `create` command: one flag carries the
/// free text, `value_flags` take the next token, anything else is appended to the text.
struct FlagArgs {
    text: String,
    values: Vec<(&'static str, Option<String>)>,
}

impl FlagArgs {
    fn parse(
        mut tokens: impl Iterator<Item = String>,
        text_flag: &str,
        value_flags: &[&'static str],
    ) -> Self {
        let mut text = String::new();
        let mut values = Vec::new();
        while let Some(token) = tokens.next() {
            if token == text_flag {
                if let Some(value) = tokens.next() {
                    text = value;
                }
            } else if let Some(flag) = value_flags.iter().find(|flag| **flag == token.as_str()) {
                values.push((*flag, tokens.next()));
            } else {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(&token);
            }
        }
        Self { text, values }
    }

    /// Last value given for `flag`, ignoring occurrences that had no value.
    fn last(&self, flag: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .filter(|(name, _)| *name == flag)
            .find_map(|(_, value)| value.as_deref())
    }

    /// Value of the last occurrence of `flag`; a trailing flag without a value resets to `None`.
    fn last_occurrence(&self, flag: &str) -> Option<String> {
        self.values
            .iter()
            .rev()
            .find(|(name, _)| *name == flag)
            .and_then(|(_, value)| value.clone())
    }

    fn all(&self, flag: &str) -> Vec<String> {
        self.values
            .iter()
            .filter(|(name, _)| *name == flag)
            .filter_map(|(_, value)| value.clone())
            .collect()
    }
}

impl State {
    /// Show a command result: success as a system message, failure in the status line.
    fn report(&mut self, result: Result<String, String>, label: &str) {
        match result {
            Ok(text) => self.push_system(&text),
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.label_error_err",
                    &[
                        (
                            "label",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&label)),
                        ),
                        ("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err))),
                    ],
                ))
            }
        }
    }

    pub(super) fn handle_github_command(&mut self, rest: &str) {
        let (sub, args) = split_subcommand(rest);
        let (sub, args) = (sub.to_owned(), args.to_owned());
        match sub.as_str() {
            "pr-view" => {
                self.open_forge_pr(&args);
                return;
            }
            "checks" => {
                self.open_forge_checks(&args);
                return;
            }
            "comment" => {
                self.forge_post_comment(&args);
                return;
            }
            "pr-page" => {
                self.open_forge_pr(&args);
                return;
            }
            "tasks" => {
                self.handle_tasks_command(&args);
                return;
            }
            _ => {}
        }
        if sub == "create-pr" {
            self.forge_create_pr(args, Vec::new());
            return;
        }
        let cwd = self.ws.cwd.clone();
        self.spawn_task(
            "forge",
            move || forge_result(&cwd, &sub, &args),
            |s, result| s.report(result, "Forge"),
        );
    }

    /// `/forge create-pr` behind the secret gate of its title and body.
    fn forge_create_pr(&mut self, args: String, accepted: Vec<Leak>) {
        let cwd = self.ws.cwd.clone();
        self.spawn_task(
            "forge",
            move || {
                let mut tokens = split_tokens(&args).into_iter();
                let title = tokens.next().unwrap_or_default();
                let body = FlagArgs::parse(tokens, "--body", &["--base"]).text;
                let mut found = Scan::default();
                secrets::add_request_text(&mut found, &title, &body);
                let mut warnings = Warnings::default();
                let result = secrets::judge(found, &accepted, true, &mut warnings)
                    .map(|()| forge_result(&cwd, "create-pr", &args));
                (args, result, warnings)
            },
            |s, (args, result, warnings)| {
                if let Some(warning) = warnings.text() {
                    s.push_system(warning);
                }
                match result {
                    Ok(result) => s.report(result, "Forge"),
                    Err(GitError::Secrets(blocked)) => {
                        s.push_system(GitError::Secrets(blocked.clone()).to_string());
                        s.open_secret_stop(StopKind::PullRequest, blocked.leaks, |s, ok| {
                            s.forge_create_pr(args, ok);
                        });
                    }
                    Err(err) => s.report(Err(err.to_string()), "Forge"),
                }
            },
        );
    }

    pub(super) fn handle_linear_command(&mut self, rest: &str) {
        let (sub, args) = split_subcommand(rest);
        let (sub, args) = (sub.to_owned(), args.to_owned());
        self.spawn_task(
            "linear",
            move || linear_result(&sub, &args),
            |s, result| s.report(result, "Linear"),
        );
    }

    pub(super) fn handle_jira_command(&mut self, rest: &str) {
        let (sub, args) = split_subcommand(rest);
        let (sub, args) = (sub.to_owned(), args.to_owned());
        self.spawn_task(
            "jira",
            move || jira_result(&sub, &args),
            |s, result| s.report(result, "Jira"),
        );
    }
}

/// One-line forge status for `cwd`, preferring the detected remote's forge.
fn forge_status(cwd: &Path, remote: Option<ForgeRemote>) -> Result<String, String> {
    let (kind, project, cli, available) = match remote {
        Some(remote) => {
            let forge = lumen_integrations::forge::forge_for_remote(&remote);
            let available = forge.as_ref().is_ok_and(|forge| forge.available());
            (
                remote.kind.label().to_owned(),
                remote.project_path(),
                remote.kind.cli().unwrap_or("none").to_owned(),
                available,
            )
        }
        None => {
            let forge = forge_for_cwd(cwd)?;
            (
                forge.kind().label().to_owned(),
                String::new(),
                forge.kind().cli().unwrap_or("none").to_owned(),
                forge.available(),
            )
        }
    };
    let state = if available {
        "available"
    } else if cli == "none" {
        "no CLI backend yet"
    } else {
        "CLI not installed"
    };
    let state = lumen_i18n::tr_source(state);
    if project.is_empty() {
        Ok(format!("{kind} ({cli}): {state}"))
    } else {
        Ok(format!("{kind} {project} ({cli}): {state}"))
    }
}

/// Parse `[limit] [query]` from a list command's arguments.
fn limit_and_query(args: &str, default_limit: usize) -> (usize, Option<&str>) {
    let mut parts = args.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("");
    if let Ok(limit) = first.parse::<usize>() {
        (limit, parts.next().map(str::trim))
    } else if first.is_empty() {
        (default_limit, None)
    } else {
        (default_limit, Some(args))
    }
}

fn forge_result(cwd: &Path, sub: &str, args: &str) -> Result<String, String> {
    let remote = detect_remote(cwd);
    match sub {
        "" | "status" => forge_status(cwd, remote),
        "pr" | "prs" | "pr-list" => {
            let (limit, query) = limit_and_query(args, 10);
            let forge = forge_for_cwd(cwd)?;
            forge
                .pr_list(cwd, limit, "open", query)
                .map(|items| format_pr_list(&items))
        }
        "pr-view" => {
            let forge = forge_for_cwd(cwd)?;
            forge
                .pr_detail(cwd, args)
                .map(|detail| format_pr_list(std::slice::from_ref(&detail.pr)))
        }
        "checks" => {
            let forge = forge_for_cwd(cwd)?;
            forge.checks(cwd, args).map(|checks| format_checks(&checks))
        }
        "issues" | "issue-list" => {
            let (limit, query) = limit_and_query(args, 20);
            let forge = forge_for_cwd(cwd)?;
            forge
                .issues(cwd, limit, "open", query)
                .map(|items| format_issue_list(&items))
        }
        "create-pr" => {
            let mut tokens = split_tokens(args).into_iter();
            let title = tokens.next().unwrap_or_default();
            let flags = FlagArgs::parse(tokens, "--body", &["--base"]);
            let base = flags.last_occurrence("--base");
            let body = flags.text;
            let forge = forge_for_cwd(cwd)?;
            forge
                .pr_create(cwd, &title, &body, base.as_deref())
                .map(|item| format!("Created #{} · {} · {}", item.id, item.title, item.url))
        }
        "create-issue" => {
            let mut tokens = split_tokens(args).into_iter();
            let title = tokens.next().unwrap_or_default();
            let flags = FlagArgs::parse(tokens, "--body", &["--label"]);
            let labels = flags.all("--label");
            let body = flags.text;
            let forge = forge_for_cwd(cwd)?;
            forge
                .issue_create(cwd, &title, &body, &labels)
                .map(|item| format!("Created #{} · {} · {}", item.id, item.title, item.url))
        }
        "review" => {
            let mut tokens = split_tokens(args).into_iter();
            let verdict = match tokens
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "approve" | "approved" => ReviewVerdict::Approve,
                "request-changes" | "request_changes" | "changes" => ReviewVerdict::RequestChanges,
                "comment" => ReviewVerdict::Comment,
                other => {
                    return Err(lumen_i18n::tr_with(
                        "korean.msg.unknown_review_verdict_use_approve_reque",
                        &[("other", &other)],
                    ));
                }
            };
            let body = tokens.collect::<Vec<_>>().join(" ");
            let forge = forge_for_cwd(cwd)?;
            let number = forge.pr_detail(cwd, "")?.pr.number;
            forge
                .pr_review(cwd, number, verdict, &body)
                .map(|()| format!("Reviewed #{number}"))
        }
        "merge" => {
            let mut tokens = split_tokens(args).into_iter();
            let selector = tokens.next().unwrap_or_default();
            let method = tokens
                .next()
                .and_then(|raw| MergeMethod::parse(&raw))
                .unwrap_or(MergeMethod::Merge);
            let forge = forge_for_cwd(cwd)?;
            forge.merge(cwd, &selector, method)
        }
        other => Err(lumen_i18n::tr_with(
            "korean.msg.unknown_forge_subcommand_use_status_prs",
            &[("other", &other)],
        )),
    }
}

fn format_checks(checks: &[CheckItem]) -> String {
    if checks.is_empty() {
        lumen_i18n::tr("korean.msg.no_checks")
    } else {
        checks
            .iter()
            .map(|check| {
                format!(
                    "{} · {} · {} · {}",
                    check.name, check.status, check.conclusion, check.url
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn linear_result(sub: &str, args: &str) -> Result<String, String> {
    match sub {
        "" | "status" => Ok(format!(
            "Linear: {}",
            if lumen_integrations::forge::linear_configured() {
                lumen_i18n::tr("korean.msg.configured_linear_api_key")
            } else {
                lumen_i18n::tr("korean.msg.not_configured_set_linear_api_key")
            }
        )),
        "search" | "ls" | "issues" => {
            let mut tokens = args.split_whitespace();
            let query = tokens.next().unwrap_or("");
            let limit = tokens
                .next()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(20);
            lumen_integrations::forge::linear_issues(query, limit)
                .map(|items| format_issue_list(&items))
        }
        "create" => {
            let mut tokens = split_tokens(args).into_iter();
            let title = tokens.next().unwrap_or_default();
            let flags = FlagArgs::parse(tokens, "--description", &["--team"]);
            let team = flags.last("--team").unwrap_or_default().to_owned();
            let description = flags.text;
            lumen_integrations::forge::linear_create_issue(&title, &description, &team).map(
                |item| {
                    lumen_i18n::tr_with(
                        "korean.msg.created_linear_issue",
                        &[("a1", &item.id), ("a2", &item.title), ("a3", &item.url)],
                    )
                },
            )
        }
        other => Err(lumen_i18n::tr_with(
            "korean.msg.unknown_linear_subcommand_use_status_sea",
            &[("other", &other)],
        )),
    }
}

fn jira_result(sub: &str, args: &str) -> Result<String, String> {
    match sub {
        "" | "status" => Ok(format!(
            "Jira: {}",
            if lumen_integrations::forge::jira_configured() {
                "configured (JIRA_BASE_URL/JIRA_EMAIL/JIRA_API_TOKEN)"
            } else {
                "not configured"
            }
        )),
        "search" | "ls" | "issues" => {
            let mut tokens = args.split_whitespace();
            let query = tokens.next().unwrap_or("");
            let limit = tokens
                .next()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(20);
            lumen_integrations::forge::jira_issues(query, limit)
                .map(|items| format_issue_list(&items))
        }
        "create" => {
            let mut tokens = split_tokens(args).into_iter();
            let project = tokens.next().unwrap_or_default();
            let summary = tokens.next().unwrap_or_default();
            let flags = FlagArgs::parse(tokens, "--description", &["--type"]);
            let issue_type = flags.last("--type").unwrap_or("Task").to_owned();
            let description = flags.text;
            lumen_integrations::forge::jira_create_issue(
                &project,
                &summary,
                &description,
                &issue_type,
            )
            .map(|item| {
                lumen_i18n::tr_with(
                    "korean.msg.created_jira_issue",
                    &[("a1", &item.id), ("a2", &item.title), ("a3", &item.url)],
                )
            })
        }
        other => Err(lumen_i18n::tr_with(
            "korean.msg.unknown_jira_subcommand_use_status_searc",
            &[("other", &other)],
        )),
    }
}
