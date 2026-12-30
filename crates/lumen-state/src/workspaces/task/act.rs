//! One repository's part of a task action: the secret gate, then commit, push or pull request.

use std::time::Duration;

use lumen_common::secrets::outgoing::{COMMIT_MESSAGE, Outgoing};
use lumen_common::secrets::scan::{Leak, scan_text};
use lumen_git::GitError;
use lumen_i18n::{Arg, tr, tr_args};
use lumen_integrations::forge::PrCreate;
use lumen_workspace::task_group::{self, Member};

use super::TaskAction;
use crate::git::secrets::{self, Accepted, Warnings};

/// How long a push before a pull request and the request itself may take.
const PR_TIMEOUT: Duration = Duration::from_secs(120);

/// Commit, push or open a pull request for one repository; the text says what happened.
pub(super) fn act(
    action: TaskAction,
    task: &str,
    repositories: &[String],
    member: &Member,
    message: &str,
    accepted: &Accepted,
) -> Result<String, GitError> {
    let mut warnings = Warnings::default();
    let said = act_gated(
        action,
        task,
        repositories,
        member,
        message,
        accepted,
        &mut warnings,
    )?;
    Ok(match warnings.text() {
        Some(warning) => format!("{said} {warning}"),
        None => said,
    })
}

fn act_gated(
    action: TaskAction,
    task: &str,
    repositories: &[String],
    member: &Member,
    message: &str,
    accepted: &Accepted,
    warnings: &mut Warnings,
) -> Result<String, GitError> {
    // Findings are named `repository/path`, so one question covers the whole task.
    let gate = |what, push: bool, title_body: Option<(&str, &str)>, warnings: &mut Warnings| {
        let mut found = secrets::read(&member.path, what)?;
        if what == Outgoing::WorkTree {
            scan_text(COMMIT_MESSAGE, 1, message, &mut found.leaks);
        }
        if let Some((title, body)) = title_body {
            secrets::add_request_text(&mut found, title, body);
        }
        for leak in &mut found.leaks {
            leak.path = format!("{}/{}", member.label, leak.path);
        }
        let allowed: &[Leak] = if accepted.push == push {
            &accepted.leaks
        } else {
            &[]
        };
        secrets::judge(found, allowed, push, warnings)
    };
    match action {
        TaskAction::Commit => {
            gate(Outgoing::WorkTree, false, None, warnings)?;
            Ok(tr(
                if task_group::commit_all(member, message).map_err(GitError::Local)? {
                    "task.result.committed"
                } else {
                    "task.result.nothing"
                },
            ))
        }
        TaskAction::Push => {
            if task_group::inspect(member).commits == 0 {
                return Ok(tr("task.result.no_commits"));
            }
            gate(Outgoing::Push(None), true, None, warnings)?;
            task_group::push(member).map_err(GitError::Local)?;
            Ok(tr("task.result.pushed"))
        }
        TaskAction::PullRequest => {
            let status = task_group::inspect(member);
            if status.commits == 0 {
                return Ok(tr("task.result.no_commits"));
            }
            if !status.files.is_empty() {
                return Err(GitError::Local(tr("task.result.commit_first")));
            }
            let base = member
                .base
                .strip_prefix("origin/")
                .unwrap_or(&member.base)
                .to_owned();
            let title = if message.is_empty() {
                task.replace(['-', '_'], " ")
            } else {
                message.lines().next().unwrap_or(task).to_owned()
            };
            let body = format!(
                "Part of task `{task}`, which changes: {}.",
                repositories.join(", ")
            );
            gate(Outgoing::Push(None), true, Some((&title, &body)), warnings)?;
            task_group::push(member).map_err(GitError::Local)?;
            let new = PrCreate {
                title,
                body,
                base: (base != "HEAD").then_some(base),
                ..PrCreate::default()
            };
            let url = crate::git::create_request(&member.path, new, None, PR_TIMEOUT)
                .map_err(GitError::Local)?;
            let url = url
                .split_whitespace()
                .rfind(|word| word.starts_with("http"));
            Ok(match url {
                Some(url) => tr_args("task.result.requested", &[("url", Arg::Str(url))]),
                None => tr("task.result.requested_no_url"),
            })
        }
        TaskAction::Refresh | TaskAction::Resume => Ok(String::new()),
    }
}
