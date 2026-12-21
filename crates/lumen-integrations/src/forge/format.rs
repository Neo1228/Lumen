//! One-line rendering of issues and pull requests for slash-command output.

use std::fmt::Write as _;

use super::{IssueItem, PrStatus};

/// Render issues as one line per item for slash-command output.
pub fn format_issue_list(items: &[IssueItem]) -> String {
    if items.is_empty() {
        return "No issues found.".to_owned();
    }
    let lines: Vec<String> = items
        .iter()
        .map(|item| {
            let source = if item.source.is_empty() {
                "issue"
            } else {
                &item.source
            };
            let mut line = format!("[{source}] {} {} ({})", item.id, item.title, item.state);
            if !item.assignee.is_empty() {
                let _ = write!(line, " @{}", item.assignee);
            }
            if !item.labels.is_empty() {
                let _ = write!(line, " [{}]", item.labels.join(", "));
            }
            if !item.url.is_empty() {
                let _ = write!(line, " {}", item.url);
            }
            line
        })
        .collect();
    lines.join("\n")
}

/// Render pull requests as one line per item for slash-command output.
pub fn format_pr_list(items: &[PrStatus]) -> String {
    if items.is_empty() {
        return "No pull requests found.".to_owned();
    }
    let lines: Vec<String> = items
        .iter()
        .map(|pr| {
            let mut line = format!(
                "#{} {} [{}] {} -> {} mergeable:{} checks:{}",
                pr.number, pr.title, pr.state, pr.head_ref, pr.base_ref, pr.mergeable, pr.checks
            );
            if !pr.url.is_empty() {
                let _ = write!(line, " {}", pr.url);
            }
            line
        })
        .collect();
    lines.join("\n")
}
