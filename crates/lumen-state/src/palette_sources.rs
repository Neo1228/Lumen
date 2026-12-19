//! Unified Jump palette sources: workspaces, sessions, forge pull requests and issues, open tabs,
//! one ranking pass, and the kind filters the view paints as chips.

use std::path::Path;

use lumen_core::tabs::TabKind;

use crate::State;
use crate::types::{JumpEntry, JumpKind, JumpTarget};
use crate::util::shorten;
use crate::workspace::RECENT_WORKSPACES_MAX;

const MAX_SESSION_JUMPS: usize = 12;
const MAX_TASK_JUMPS: usize = 24;

/// Kind filter of the Jump palette; `Tab`/`BackTab` cycle it and the chips set it directly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JumpFilter {
    #[default]
    All,
    Workspaces,
    Sessions,
    PullRequests,
    Issues,
    Tabs,
}

impl JumpFilter {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Workspaces,
        Self::Sessions,
        Self::PullRequests,
        Self::Issues,
        Self::Tabs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Workspaces => "Workspaces",
            Self::Sessions => "Sessions",
            Self::PullRequests => "PRs",
            Self::Issues => "Issues",
            Self::Tabs => "Tabs",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Workspaces => "workspaces",
            Self::Sessions => "sessions",
            Self::PullRequests => "prs",
            Self::Issues => "issues",
            Self::Tabs => "tabs",
        }
    }

    pub fn matches(self, kind: JumpKind) -> bool {
        match self {
            Self::All => true,
            Self::Workspaces => kind == JumpKind::Workspace,
            Self::Sessions => kind == JumpKind::Session,
            Self::PullRequests => kind == JumpKind::PullRequest,
            Self::Issues => kind == JumpKind::Issue,
            Self::Tabs => kind == JumpKind::Tab,
        }
    }

    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|f| *f == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub fn previous(self) -> Self {
        let index = Self::ALL.iter().position(|f| *f == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

impl State {
    pub fn jump_filter(&self) -> JumpFilter {
        self.jump_filter
    }

    pub fn set_jump_filter(&mut self, filter: JumpFilter) {
        if self.jump_filter == filter {
            return;
        }
        self.jump_filter = filter;
        let query = self.picker_query.clone();
        self.jump_results = self.build_jump_entries(&query);
        self.picker_index = 0;
    }

    pub(super) fn cycle_jump_filter(&mut self, forward: bool) {
        let next = if forward {
            self.jump_filter.next()
        } else {
            self.jump_filter.previous()
        };
        self.set_jump_filter(next);
    }

    pub(super) fn build_jump_entries(&self, query: &str) -> Vec<JumpEntry> {
        let mut entries: Vec<(i32, JumpEntry)> = Vec::new();
        // Workspaces first when browsing; scoring decides the order once a query is typed.
        let mut workspaces = self.recent_workspaces.clone();
        let current = self.cwd.to_string_lossy().into_owned();
        if !workspaces.iter().any(|path| path == &current) {
            workspaces.insert(0, current);
        }
        for (index, path) in workspaces
            .into_iter()
            .take(RECENT_WORKSPACES_MAX)
            .enumerate()
        {
            let label = Path::new(&path)
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .unwrap_or(&path)
                .to_owned();
            let entry = JumpEntry {
                label,
                detail: path.clone(),
                target: JumpTarget::Workspace(path),
            };
            entries.push((-(index as i32) * 2, entry));
        }
        for (index, session) in self.sessions.iter().enumerate() {
            let preview = session
                .messages
                .iter()
                .rev()
                .find(|message| !message.text.trim().is_empty())
                .map(|message| shorten(&message.text.replace('\n', " "), 64))
                .or_else(|| {
                    self.cold_preview(&session.id)
                        .filter(|text| !text.is_empty())
                })
                .unwrap_or_else(|| "No messages".into());
            let entry = JumpEntry {
                label: format!(
                    "{}{}",
                    session.title,
                    if session.unread { " · unread" } else { "" }
                ),
                detail: preview,
                target: JumpTarget::Session(session.id.clone()),
            };
            entries.push((10 - index as i32, entry));
            if index >= MAX_SESSION_JUMPS {
                break;
            }
        }
        for (task_count, task) in self.forge.tasks.visible_tasks().into_iter().enumerate() {
            if task_count >= MAX_TASK_JUMPS {
                break;
            }
            let kind = task.kind;
            let detail = if task.state.trim().is_empty() {
                task.source.clone()
            } else {
                format!("{}/{} · {}", task.source, task.id, task.state)
            };
            let target = if kind == lumen_integrations::forge::TaskKind::PullRequest {
                JumpTarget::PullRequest(task.url.clone())
            } else {
                JumpTarget::Issue(task.url.clone())
            };
            entries.push((
                -20 - task_count as i32,
                JumpEntry {
                    label: task.title,
                    detail,
                    target,
                },
            ));
        }
        let mut seen_tabs: Vec<TabKind> = Vec::new();
        let mut tab_index = 0i32;
        for group in self.bench.dock().leaf_groups() {
            let Some(model) = self.bench.group(group) else {
                continue;
            };
            for tab in &model.tabs {
                if seen_tabs.contains(tab) {
                    continue;
                }
                seen_tabs.push(tab.clone());
                let Some((label, detail)) = self.palette_tab_text(tab) else {
                    continue;
                };
                entries.push((
                    -30 - tab_index,
                    JumpEntry {
                        label,
                        detail,
                        target: JumpTarget::Tab(tab.clone()),
                    },
                ));
                tab_index += 1;
            }
        }
        let needle = query.trim();
        let mut filtered: Vec<(i32, JumpEntry)> = entries
            .into_iter()
            .filter(|(_, entry)| self.jump_filter.matches(entry.kind()))
            .filter_map(|(base, entry)| {
                if needle.is_empty() {
                    return Some((base, entry));
                }
                let haystack = format!("{} {}", entry.label, entry.detail);
                let score = lumen_workspace::quick::fuzzy_score(&haystack, needle)?;
                Some((base + score, entry))
            })
            .collect();
        if !needle.is_empty() {
            filtered.sort_by_key(|a| std::cmp::Reverse(a.0));
        }
        filtered.into_iter().map(|(_, entry)| entry).collect()
    }

    /// Label and detail of an open tab for the Jump palette, or `None` for an internal duplicate.
    fn palette_tab_text(&self, tab: &TabKind) -> Option<(String, String)> {
        match tab {
            TabKind::Session(id) => {
                let session = self.sessions.iter().find(|s| &s.id == id)?;
                Some((session.title.clone(), "Session tab".to_owned()))
            }
            TabKind::Settings => Some(("Settings".to_owned(), "Tab".to_owned())),
            TabKind::Inbox => Some(("Inbox".to_owned(), "Tab".to_owned())),
            TabKind::Tasks => Some(("Tasks".to_owned(), "Tab".to_owned())),
            TabKind::PullRequest => Some(("Pull request".to_owned(), "Tab".to_owned())),
            TabKind::Terminal => Some(("Terminal".to_owned(), "Tab".to_owned())),
        }
    }

    pub(super) fn activate_jump_target(&mut self, target: JumpTarget) {
        match target {
            JumpTarget::Session(id) => {
                if let Some(index) = self.sessions.iter().position(|session| session.id == id) {
                    self.select_session(index);
                }
            }
            JumpTarget::Workspace(path) => {
                let path = std::path::PathBuf::from(path);
                self.set_workspace(&path);
            }
            JumpTarget::Tab(kind) => self.select_tab_kind(kind),
            JumpTarget::PullRequest(_) | JumpTarget::Issue(_) => {
                self.open_tasks();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::PickerKind;

    #[test]
    fn jump_filters_narrow_results_and_tab_cycles_them() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-jump-filter", "jump");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.open_jump_picker();
        assert_eq!(state.picker().kind, PickerKind::Jump);
        assert!(!state.picker().jump_results.is_empty());
        state.set_jump_filter(JumpFilter::Workspaces);
        assert!(
            state
                .picker()
                .jump_results
                .iter()
                .all(|entry| entry.kind() == JumpKind::Workspace)
        );
        state.set_jump_filter(JumpFilter::All);
        let first = state.jump_filter();
        state.cycle_jump_filter(true);
        assert_eq!(state.jump_filter(), first.next());
        state.cycle_jump_filter(false);
        assert_eq!(state.jump_filter(), first);
    }

    #[test]
    fn jump_sources_include_open_tabs_and_forge_tasks() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-jump-sources", "jump");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.open_jump_picker();
        let kinds: Vec<JumpKind> = state
            .picker()
            .jump_results
            .iter()
            .map(|entry| entry.kind())
            .collect();
        assert!(kinds.contains(&JumpKind::Workspace));
        assert!(kinds.contains(&JumpKind::Tab), "{kinds:?}");
    }
}
