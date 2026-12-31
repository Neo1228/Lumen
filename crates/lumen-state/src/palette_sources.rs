//! Unified Jump palette sources: workspaces, sessions, forge pull requests and issues, open tabs,
//! one ranking pass, and the kind filters the view paints as chips.

use std::path::Path;

use lumen_core::tabs::TabKind;

use crate::State;
use crate::types::{JumpEntry, JumpKind, JumpMeta, JumpStatus, JumpTarget};
use crate::util::shorten;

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
    Bots,
    /// The prompt outline of the open chat; not part of `All`.
    Prompts,
}

impl JumpFilter {
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::Workspaces,
        Self::Sessions,
        Self::PullRequests,
        Self::Issues,
        Self::Tabs,
        Self::Bots,
        Self::Prompts,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Workspaces => "Workspaces",
            Self::Sessions => "Sessions",
            Self::PullRequests => "PRs",
            Self::Issues => "Issues",
            Self::Tabs => "Tabs",
            Self::Bots => "Bots",
            Self::Prompts => "Prompts",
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
            Self::Bots => "bots",
            Self::Prompts => "prompts",
        }
    }

    pub fn matches(self, kind: JumpKind) -> bool {
        match self {
            Self::All => kind != JumpKind::Prompt,
            Self::Workspaces => kind == JumpKind::Workspace,
            Self::Sessions => kind == JumpKind::Session,
            Self::PullRequests => kind == JumpKind::PullRequest,
            Self::Issues => kind == JumpKind::Issue,
            Self::Tabs => kind == JumpKind::Tab,
            Self::Bots => kind == JumpKind::Bot,
            Self::Prompts => kind == JumpKind::Prompt,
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

fn workspace_key(path: &str) -> String {
    lumen_common::paths::canonicalize(path)
        .unwrap_or_else(|_| std::path::PathBuf::from(path))
        .to_string_lossy()
        .into_owned()
}

/// `3d`, `5h`, `12m`, `now`: the age Jump rows show (`then` is unix seconds; 0 means unknown).
pub(crate) fn compact_age(now: u64, then: u64) -> String {
    if then == 0 {
        return String::new();
    }
    let secs = now.saturating_sub(then);
    match secs {
        0..=59 => lumen_i18n::tr_source("now"),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86_399 => format!("{}h", secs / 3600),
        86_400..=2_591_999 => format!("{}d", secs / 86_400),
        2_592_000..=31_535_999 => format!("{}mo", secs / 2_592_000),
        _ => format!("{}y", secs / 31_536_000),
    }
}

impl State {
    pub fn jump_filter(&self) -> JumpFilter {
        self.palette.jump_filter
    }

    /// Open the outline of the active chat: one row per prompt, newest selected.
    pub fn open_prompt_outline(&mut self) {
        let id = self.active_session_id();
        self.hydrate_session(&id);
        self.open_jump_picker();
        self.set_jump_filter(JumpFilter::Prompts);
        self.palette.picker_index = self.palette.jump_results.len().saturating_sub(1);
    }

    /// The user turns of the active chat, oldest first.
    fn prompt_entries(&self) -> Vec<JumpEntry> {
        let Some(session) = self.active_session() else {
            return Vec::new();
        };
        session
            .messages
            .iter()
            .enumerate()
            .filter(|(_, message)| {
                message.role == lumen_core::session::RoleKind::User
                    && !message.text.trim().is_empty()
            })
            .enumerate()
            .map(|(number, (index, message))| {
                let first = message.text.trim().lines().next().unwrap_or_default();
                JumpEntry {
                    label: shorten(first.trim(), 96),
                    detail: lumen_i18n::tr_args(
                        "chat_agents.ux.outline.number",
                        &[("number", lumen_i18n::Arg::Usize(number + 1))],
                    ),
                    target: JumpTarget::Prompt(index),
                    meta: JumpMeta::default(),
                }
            })
            .collect()
    }

    pub fn set_jump_filter(&mut self, filter: JumpFilter) {
        if self.palette.jump_filter == filter {
            return;
        }
        self.palette.jump_filter = filter;
        self.palette.jump_filter_open = false;
        let query = self.palette.picker_query.clone();
        self.palette.jump_results = self.build_jump_entries(&query);
        self.palette.picker_index = 0;
    }

    /// Open or close the Filter menu next to the search field.
    pub fn toggle_jump_filter_menu(&mut self) {
        self.palette.jump_filter_open = !self.palette.jump_filter_open;
    }

    pub(super) fn cycle_jump_filter(&mut self, forward: bool) {
        let next = if forward {
            self.palette.jump_filter.next()
        } else {
            self.palette.jump_filter.previous()
        };
        self.set_jump_filter(next);
    }

    /// Cmd+1…6 opens that row of the jump palette; the rows show the same digits.
    pub(crate) fn jump_row_chord(&mut self, chord: lumen_input::Chord) -> bool {
        if self.palette.picker != crate::types::PickerKind::Jump
            || !chord.mods.cmd
            || chord.mods.alt
        {
            return false;
        }
        let lumen_input::ChordKey::Char(key @ '1'..='6') = chord.key else {
            return false;
        };
        let row = key as usize - '1' as usize;
        if row < self.palette.jump_results.len() {
            self.picker_pick(row);
        }
        true
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one pass over every Jump source keeps the ranking in one place"
    )]
    pub(super) fn build_jump_entries(&self, query: &str) -> Vec<JumpEntry> {
        let mut entries: Vec<(i32, JumpEntry)> = Vec::new();
        let now = lumen_core::timeutil::now_secs();
        // Workspaces first when browsing; scoring decides the order once a query is typed.
        // Current and recent workspaces lead, then every awake worktree from the sidebar scan.
        let mut workspaces = self.ws.recent_workspaces.clone();
        let current = self.ws.cwd.to_string_lossy().into_owned();
        if !workspaces.iter().any(|path| path == &current) {
            workspaces.insert(0, current);
        }
        let mut seen: Vec<String> = workspaces.iter().map(|path| workspace_key(path)).collect();
        for path in self.awake_workspace_paths() {
            let key = workspace_key(&path);
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            workspaces.push(path);
        }
        for (index, path) in workspaces.into_iter().enumerate() {
            let label = Path::new(&path)
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .unwrap_or(&path)
                .to_owned();
            let meta = self.workspace_jump_meta(&path);
            let entry = JumpEntry {
                label,
                detail: path.clone(),
                target: JumpTarget::Workspace(path),
                meta,
            };
            entries.push((-(index as i32) * 2, entry));
        }
        self.push_bot_jumps(&mut entries);
        self.push_session_jumps(query, now, &mut entries);
        self.push_task_jumps(&mut entries);
        self.push_tab_jumps(&mut entries);
        if self.palette.jump_filter == JumpFilter::Prompts {
            // In chat order, so the outline reads like the chat; a query only narrows it.
            let needle = query.trim().to_lowercase();
            let mut prompts = self.prompt_entries();
            prompts.retain(|entry| entry.label.to_lowercase().contains(&needle));
            return prompts;
        }
        let raw = query.trim();
        let bot_scope = raw.strip_prefix('@');
        let needle = bot_scope.unwrap_or(raw).trim();
        let mut filtered: Vec<(i32, JumpEntry)> = entries
            .into_iter()
            .filter(|(_, entry)| {
                if bot_scope.is_some() {
                    entry.kind() == JumpKind::Bot
                } else {
                    self.palette.jump_filter.matches(entry.kind())
                }
            })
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

    /// One row per bot.
    fn push_bot_jumps(&self, entries: &mut Vec<(i32, JumpEntry)>) {
        if self.bots_enabled() {
            for (index, bot) in self.bots_list().iter().enumerate() {
                let detail = bot
                    .instructions
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .map(|line| shorten(line.trim(), 64))
                    .unwrap_or_default();
                entries.push((
                    -1 - index as i32,
                    JumpEntry {
                        label: bot.name.clone(),
                        detail,
                        target: JumpTarget::Bot(bot.id.clone()),
                        meta: JumpMeta {
                            project: lumen_i18n::tr("state.palette.bots"),
                            status: if self
                                .bots_sidebar_rows()
                                .iter()
                                .any(|row| row.id == bot.id && row.running)
                            {
                                JumpStatus::Working
                            } else if bot.paused {
                                JumpStatus::Sleeping
                            } else {
                                JumpStatus::Idle
                            },
                            ..JumpMeta::default()
                        },
                    },
                ));
            }
        }
    }

    /// The recent chats, previewed by the line the query matched.
    fn push_session_jumps(&self, query: &str, now: u64, entries: &mut Vec<(i32, JumpEntry)>) {
        for (index, session) in self.chats.sessions.iter().enumerate() {
            // The line that matched the query, else what the user last asked: the agent's
            // closing sentence reads alike from one session to the next.
            let needle = query.trim().to_lowercase();
            let matched = (!needle.is_empty())
                .then(|| {
                    session
                        .messages
                        .iter()
                        .rev()
                        .flat_map(|message| message.text.lines())
                        .find(|line| line.to_lowercase().contains(&needle))
                })
                .flatten();
            let preview = matched
                .or_else(|| {
                    session
                        .messages
                        .iter()
                        .rev()
                        .find(|message| {
                            message.role == lumen_core::session::RoleKind::User
                                && !message.text.trim().is_empty()
                        })
                        .map(|message| message.text.as_str())
                })
                .map(|text| shorten(&text.trim().replace('\n', " "), 64))
                .or_else(|| {
                    self.cold_preview(&session.id)
                        .filter(|text| !text.is_empty())
                })
                .unwrap_or_else(|| lumen_i18n::tr("korean.msg.no_messages"));
            let entry = JumpEntry {
                label: session.title.clone(),
                detail: preview,
                target: JumpTarget::Session(session.id.clone()),
                meta: JumpMeta {
                    age: compact_age(now, session.updated),
                    branch: String::new(),
                    project: self.workspace_name(),
                    status: if session.unread {
                        JumpStatus::Unread
                    } else {
                        JumpStatus::Idle
                    },
                    current: self
                        .active_session()
                        .is_some_and(|active| active.id == session.id),
                },
            };
            entries.push((10 - index as i32, entry));
            if index >= MAX_SESSION_JUMPS {
                break;
            }
        }
    }

    /// The open issues and pull requests.
    fn push_task_jumps(&self, entries: &mut Vec<(i32, JumpEntry)>) {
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
            let key = if task.url.is_empty() {
                task.id.clone()
            } else {
                task.url.clone()
            };
            let target = if kind == lumen_integrations::forge::TaskKind::PullRequest {
                JumpTarget::PullRequest(key)
            } else {
                JumpTarget::Issue(key)
            };
            entries.push((
                -20 - task_count as i32,
                JumpEntry {
                    label: task.title,
                    detail,
                    target,
                    meta: JumpMeta {
                        project: task.source,
                        ..JumpMeta::default()
                    },
                },
            ));
        }
    }

    /// Every open tab, once.
    fn push_tab_jumps(&self, entries: &mut Vec<(i32, JumpEntry)>) {
        let mut seen_tabs: Vec<TabKind> = Vec::new();
        let mut tab_index = 0i32;
        for group in self.layout.bench.dock().leaf_groups() {
            let Some(model) = self.layout.bench.group(group) else {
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
                        meta: JumpMeta {
                            project: self.workspace_name(),
                            current: self.tabs().active == *tab,
                            ..JumpMeta::default()
                        },
                    },
                ));
                tab_index += 1;
            }
        }
    }

    /// Folder name of the open workspace.
    fn workspace_name(&self) -> String {
        self.ws
            .cwd
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }

    /// Branch, repository, age and status of a workspace row, from the last worktree scan.
    fn workspace_jump_meta(&self, path: &str) -> JumpMeta {
        let now = lumen_core::timeutil::now_secs();
        let current = self.ws.cwd.to_string_lossy() == path;
        let mut meta = JumpMeta {
            current,
            ..JumpMeta::default()
        };
        let facts = self.jump_workspace_facts(path);
        if facts.known {
            meta.branch = facts.branch;
            meta.project = facts.repo;
            if let Some(time) = facts.last_commit {
                meta.age = compact_age(now, time);
            }
        } else {
            meta.project = Path::new(path)
                .parent()
                .and_then(Path::file_name)
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        }
        meta.status = if facts.sleeping {
            JumpStatus::Sleeping
        } else if current && self.turn_is_here() {
            JumpStatus::Working
        } else if facts.unread {
            JumpStatus::Unread
        } else {
            JumpStatus::Idle
        };
        meta
    }

    /// Label and detail of an open tab for the Jump palette, or `None` for an internal duplicate.
    fn palette_tab_text(&self, tab: &TabKind) -> Option<(String, String)> {
        match tab {
            TabKind::Session(id) => {
                let session = self.chats.sessions.iter().find(|s| &s.id == id)?;
                Some((
                    Self::display_session_title(&session.title),
                    lumen_i18n::tr("state.palette.session_tab"),
                ))
            }
            TabKind::Settings => Some((
                lumen_i18n::tr_source("Settings"),
                lumen_i18n::tr_source("Tab"),
            )),
            TabKind::Inbox => Some((lumen_i18n::tr_source("Inbox"), lumen_i18n::tr_source("Tab"))),
            TabKind::Tasks => Some((lumen_i18n::tr_source("Tasks"), lumen_i18n::tr_source("Tab"))),
            TabKind::PullRequest => Some((
                lumen_i18n::tr_source("Pull request"),
                lumen_i18n::tr_source("Tab"),
            )),
            TabKind::Terminal => Some((
                lumen_i18n::tr_source("Terminal"),
                lumen_i18n::tr_source("Tab"),
            )),
            TabKind::Diff => Some((lumen_i18n::tr_source("Diff"), lumen_i18n::tr_source("Tab"))),
            TabKind::Browser => Some((
                lumen_i18n::tr_source("Browser"),
                lumen_i18n::tr_source("Tab"),
            )),
            TabKind::Editor(path) => Some((
                path.rsplit('/').next().unwrap_or(path).to_owned(),
                lumen_i18n::tr_source("File tab"),
            )),
        }
    }

    pub(super) fn activate_jump_target(&mut self, target: JumpTarget) {
        match target {
            JumpTarget::Session(id) => {
                if let Some(index) = self
                    .chats
                    .sessions
                    .iter()
                    .position(|session| session.id == id)
                {
                    self.select_session(index);
                }
            }
            JumpTarget::Workspace(path) => {
                let path = std::path::PathBuf::from(path);
                self.set_workspace(&path);
            }
            JumpTarget::Tab(kind) => self.select_tab_kind(kind),
            JumpTarget::Bot(id) => {
                self.bots_open(Some(&id));
            }
            JumpTarget::Prompt(index) => self.request_chat_reveal(index, 0),
            JumpTarget::PullRequest(url) | JumpTarget::Issue(url) => {
                self.open_jump_task(&url);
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
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-jump-filter", "jump");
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
}
