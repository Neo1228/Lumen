//! Full text for shell rows whose drawn label may be shortened with an ellipsis.

use crate::state::ViewFilter;
use crate::state::i18n::Arg;
use crate::view::i18n::{tr, tr_args};

use super::super::prelude::*;

/// The complete label behind a hovered shell row key, or `None` when the key is not ours.
pub(in crate::view) fn label(state: &State, key: &str) -> Option<String> {
    if let Some(index) = key
        .strip_prefix("session.")
        .and_then(|text| text.parse::<usize>().ok())
    {
        return state
            .sessions()
            .get(index)
            .map(|session| State::display_session_title(&session.title));
    }
    if let Some(index) = key
        .strip_prefix("ws.open.")
        .or_else(|| key.strip_prefix("ws.card."))
        .or_else(|| key.strip_prefix("ws.pr."))
        .and_then(|text| text.parse::<usize>().ok())
    {
        return workspace_tooltip(state, index);
    }
    if let Some(index) = key
        .strip_prefix("ws.run.")
        .and_then(|text| text.parse::<usize>().ok())
    {
        return state.workspace_row_view(index).map(|row| {
            if row.running {
                tr("review_loop.run.stop")
            } else {
                tr_args(
                    "review_loop.run.hint",
                    &[(
                        "port",
                        Arg::Usize(usize::from(state.worktree_port(&row.path))),
                    )],
                )
            }
        });
    }
    if let Some(index) = key
        .strip_prefix("workspaces.repo.")
        .and_then(|text| text.parse::<usize>().ok())
    {
        return state
            .workspace_list_view()
            .groups
            .get(index)
            .map(|group| group.name.clone());
    }
    if key == "workspaces.empty" {
        return Some(empty_workspace_text(state));
    }
    if key == "workspaces.more" {
        let hidden = state
            .workspace_section(state.sidebar_height())
            .map(|section| section.hidden)
            .unwrap_or(0);
        return (hidden > 0)
            .then(|| tr_args("shell.workspaces.more", &[("n", Arg::Usize(hidden))]));
    }
    if let Some(title) = tab_title(state, key) {
        return Some(title);
    }
    if key == "agent.card" {
        let (label, _) = super::agents::agent_card_label(state);
        let status = state.status();
        return Some(
            if status.eq_ignore_ascii_case(&label) || status.is_empty() {
                label
            } else {
                format!("{label} · {status}")
            },
        );
    }
    if key == "status.text" {
        return Some(format!("{} · {}", state.provider_label(), state.status()));
    }
    if let Some(id) = key.strip_prefix("agent.")
        && let Ok(id) = id.parse::<u32>()
        && let Some(run) = state.agents().iter().find(|run| run.id == id)
    {
        let role = crate::state::i18n::tr_source(run.role.label());
        return Some(format!("{role} #{} · {}", run.id, run.title));
    }
    None
}

fn workspace_tooltip(state: &State, index: usize) -> Option<String> {
    let row = state.workspace_row_view(index)?;
    let branch = if row.branch.is_empty() {
        tr("shell.workspaces.detached")
    } else {
        row.branch.clone()
    };
    let mut text = format!("{} · {branch}", row.name);
    if let Some(pr) = &row.pr {
        let checks = pr.ci_label();
        let checks = if checks.is_empty() {
            String::new()
        } else {
            tr_args(
                "shell.workspaces.pr_checks",
                &[("checks", Arg::Str(&checks))],
            )
        };
        text.push_str(" · ");
        text.push_str(&tr_args(
            "shell.workspaces.pr_aria",
            &[
                ("label", Arg::Str(&pr.label())),
                ("state", Arg::Str(&pr.state_text())),
                ("checks", Arg::Str(&checks)),
            ],
        ));
    }
    if row.agents > 0 {
        text.push_str(" · ");
        text.push_str(&tr_args(
            "shell.workspaces.agents_running",
            &[("n", Arg::Usize(row.agents))],
        ));
    }
    if let Some(overlap) = &row.overlap {
        text.push_str(" · ");
        text.push_str(&super::workspaces::overlap_text(overlap));
    }
    Some(text)
}

fn empty_workspace_text(state: &State) -> String {
    let view = state.workspace_list_view();
    if view.scanning {
        return tr("board.scanning");
    }
    if !state.input().search.trim().is_empty() {
        return tr("shell.workspaces.empty_active");
    }
    match view.view {
        ViewFilter::Active => tr("shell.workspaces.empty_active"),
        ViewFilter::Sleeping => tr("shell.workspaces.empty_sleeping"),
        ViewFilter::Archived => tr("shell.workspaces.empty_archived"),
    }
}

fn tab_title(state: &State, key: &str) -> Option<String> {
    let tail = if let Some(rest) = key.strip_prefix("tab.") {
        if rest.starts_with("close.") || rest == "new" || rest == "overflow" {
            return None;
        }
        rest
    } else if key.starts_with("dock.") {
        let (_, rest) = key.split_once('.')?;
        let (_, tail) = rest.split_once('.')?;
        if tail.starts_with("close.") || tail == "overflow" || tail == "axis" {
            return None;
        }
        tail.strip_prefix("tab.")?
    } else {
        return None;
    };
    match tail {
        "settings" => Some(tr("tab.settings")),
        "inbox" => Some(tr("tab.inbox")),
        "tasks" => Some(tr("tab.tasks")),
        "pull_request" => Some(tr("tab.pull_request")),
        "terminal" => Some(state.terminal_tab_label()),
        rest => rest
            .strip_prefix("session.")
            .and_then(|id| state.sessions().iter().find(|session| session.id == id))
            .map(|session| State::display_session_title(&session.title)),
    }
}
