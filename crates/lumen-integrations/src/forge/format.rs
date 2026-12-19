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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_issue_list_handles_empty_and_fields() {
        assert_eq!(format_issue_list(&[]), "No issues found.");
        let items = vec![
            IssueItem {
                id: "12".to_string(),
                title: "Fix login".to_string(),
                state: "open".to_string(),
                url: "https://github.com/acme/lumen/issues/12".to_string(),
                labels: vec!["bug".to_string(), "ui".to_string()],
                assignee: "alice".to_string(),
                source: "github".to_string(),
                ..IssueItem::default()
            },
            IssueItem {
                id: "LIN-3".to_string(),
                title: "Telemetry".to_string(),
                state: "Todo".to_string(),
                url: String::new(),
                labels: Vec::new(),
                assignee: String::new(),
                source: "linear".to_string(),
                ..IssueItem::default()
            },
            IssueItem {
                id: "JIRA-1".to_string(),
                title: "Docs".to_string(),
                state: "Done".to_string(),
                url: "https://jira.example.com/browse/JIRA-1".to_string(),
                labels: vec!["docs".to_string()],
                assignee: String::new(),
                source: String::new(),
                ..IssueItem::default()
            },
        ];
        let rendered = format_issue_list(&items);
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            "[github] 12 Fix login (open) @alice [bug, ui] https://github.com/acme/lumen/issues/12"
        );
        assert_eq!(lines[1], "[linear] LIN-3 Telemetry (Todo)");
        assert_eq!(
            lines[2],
            "[issue] JIRA-1 Docs (Done) [docs] https://jira.example.com/browse/JIRA-1"
        );
    }

    #[test]
    fn format_pr_list_handles_empty_and_fields() {
        assert_eq!(format_pr_list(&[]), "No pull requests found.");
        let items = vec![
            PrStatus {
                number: 5,
                title: "Forge".to_string(),
                state: "OPEN".to_string(),
                url: "https://github.com/acme/lumen/pull/5".to_string(),
                head_ref: "feat/forge".to_string(),
                base_ref: "main".to_string(),
                mergeable: "MERGEABLE".to_string(),
                checks: "2 passed".to_string(),
            },
            PrStatus {
                number: 6,
                title: "WIP".to_string(),
                state: "DRAFT".to_string(),
                url: String::new(),
                head_ref: "wip".to_string(),
                base_ref: "main".to_string(),
                mergeable: "UNKNOWN".to_string(),
                checks: "none".to_string(),
            },
        ];
        let rendered = format_pr_list(&items);
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0],
            "#5 Forge [OPEN] feat/forge -> main mergeable:MERGEABLE checks:2 passed https://github.com/acme/lumen/pull/5"
        );
        assert_eq!(
            lines[1],
            "#6 WIP [DRAFT] wip -> main mergeable:UNKNOWN checks:none"
        );
    }
}
