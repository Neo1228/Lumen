//! Grouping and sorting rows.

use super::*;

pub(crate) fn repo_name(repo: &ScanRepo) -> String {
    dir_name(&repo.root)
}

pub(crate) fn sort_rows(rows: &mut [WorkspaceRowView], sort: SortBy, order: &[String]) {
    sort_flat(rows, sort, order);
    super::super::lineage::nest_rows(rows);
}

pub(crate) fn sort_flat(rows: &mut [WorkspaceRowView], sort: SortBy, order: &[String]) {
    rows.sort_by(|a, b| {
        let by_name = a.name.to_lowercase().cmp(&b.name.to_lowercase());
        // Pinned worktrees stay on top whatever the sort.
        let pinned = b.pinned.cmp(&a.pinned);
        pinned.then_with(|| match sort {
            SortBy::Name => b.active.cmp(&a.active).then(by_name),
            SortBy::Recent => b
                .active
                .cmp(&a.active)
                .then(b.activity.cmp(&a.activity))
                .then(by_name),
            SortBy::Status => b
                .active
                .cmp(&a.active)
                .then(b.agents.cmp(&a.agents))
                .then(b.busy.cmp(&a.busy))
                .then((b.dirty > 0).cmp(&(a.dirty > 0)))
                .then(by_name),
            SortBy::Manual => {
                let rank = |path: &str| {
                    order
                        .iter()
                        .position(|stored| stored == path)
                        .unwrap_or(usize::MAX)
                };
                rank(&a.path).cmp(&rank(&b.path)).then(by_name)
            }
        })
    });
}

/// One header-less group holding every row (the flat list).
pub(crate) fn flatten(
    groups: Vec<WorkspaceGroupView>,
    sort: SortBy,
    order: &[String],
) -> Vec<WorkspaceGroupView> {
    let total = groups.iter().map(|group| group.total).sum();
    let mut rows: Vec<WorkspaceRowView> = groups.into_iter().flat_map(|group| group.rows).collect();
    sort_rows(&mut rows, sort, order);
    if rows.is_empty() {
        return Vec::new();
    }
    vec![WorkspaceGroupView {
        root: String::new(),
        name: String::new(),
        collapsed: false,
        total,
        rows,
    }]
}

/// Group key, group title and ordering rank for a row under the status or pull-request grouping.
pub(crate) fn row_group(row: &WorkspaceRowView, group_by: GroupBy) -> (String, String, u8) {
    match group_by {
        GroupBy::Status => match row.status.as_str() {
            "in-progress" | "doing" => ("status:in-progress".into(), "In progress".into(), 0),
            "in-review" => (
                "status:in-review".into(),
                lumen_i18n::tr("korean.msg.in_review"),
                1,
            ),
            "blocked" | "failed" => ("status:blocked".into(), "Blocked".into(), 2),
            "completed" | "done" => ("status:completed".into(), "Completed".into(), 3),
            "todo" => ("status:todo".into(), "Todo".into(), 4),
            "" => (
                "status:none".into(),
                lumen_i18n::tr("korean.msg.no_status"),
                5,
            ),
            other => (format!("status:{other}"), other.to_owned(), 6),
        },
        GroupBy::Pr => match row.pr.as_ref().map(WorkspacePr::state_label) {
            Some("open") => ("pr:open".into(), "Open".into(), 0),
            Some("draft") => ("pr:draft".into(), "Draft".into(), 1),
            Some("merged") => ("pr:merged".into(), "Merged".into(), 2),
            Some("closed") => ("pr:closed".into(), "Closed".into(), 3),
            _ => (
                "pr:none".into(),
                lumen_i18n::tr("korean.msg.no_pull_request"),
                4,
            ),
        },
        GroupBy::Repo | GroupBy::None => (String::new(), String::new(), 0),
    }
}

/// Regroup a flat row list by status or pull-request state, preserving sort order inside groups.
pub(crate) fn group_rows(
    rows: Vec<WorkspaceRowView>,
    group_by: GroupBy,
    sort: SortBy,
    prefs: &Prefs,
) -> Vec<WorkspaceGroupView> {
    let mut keyed: Vec<(String, String, u8, Vec<WorkspaceRowView>)> = Vec::new();
    for row in rows {
        let (key, name, rank) = row_group(&row, group_by);
        if let Some(group) = keyed.iter_mut().find(|group| group.0 == key) {
            group.3.push(row);
        } else {
            keyed.push((key, name, rank, vec![row]));
        }
    }
    keyed.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
    keyed
        .into_iter()
        .map(|(key, name, _, mut rows)| {
            sort_rows(&mut rows, sort, &prefs.order);
            let collapsed = prefs.collapsed.contains(&key);
            let total = rows.len();
            WorkspaceGroupView {
                root: key,
                name,
                collapsed,
                total,
                rows: if collapsed { Vec::new() } else { rows },
            }
        })
        .collect()
}
