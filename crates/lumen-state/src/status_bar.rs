//! Status-bar popovers: keep-awake modes, account switching, attention items, SSH hosts and a
//! lightweight resource snapshot of this process.

use lumen_integrations::keepawake::KeepAwakeMode;
use lumen_platform::process::stdout_of;

use crate::NavOverlay;
use crate::State;

/// One row of the status bar's resource popover.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceSnapshot {
    /// Resident memory of the app process, KiB.
    pub rss_kib: u64,
    pub sessions: usize,
    pub agents: usize,
    pub terminals: usize,
    pub tokens: u64,
    pub captured: Option<u64>,
}

/// What one terminal's shell and everything it started use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalUsage {
    pub pid: u32,
    pub title: String,
    pub rss_kib: u64,
    pub processes: usize,
}

/// Per-terminal memory and per-worktree disk use shown by the resource popover.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceUsage {
    pub terminals: Vec<TerminalUsage>,
    /// Worktree name and size on disk in KiB, largest first.
    pub disk: Vec<(String, u64)>,
}

/// Most worktrees one snapshot measures.
const MAX_MEASURED_WORKTREES: usize = 20;

/// Memory and process count of the tree under `root` in `ps -o pid=,ppid=,rss=` output.
fn tree_usage(table: &str, root: u32) -> (u64, usize) {
    let rows: Vec<(u32, u32, u64)> = table
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((
                fields.next()?.parse().ok()?,
                fields.next()?.parse().ok()?,
                fields.next()?.parse().ok()?,
            ))
        })
        .collect();
    let mut pending = vec![root];
    let mut seen = std::collections::HashSet::new();
    let mut rss = 0_u64;
    while let Some(pid) = pending.pop() {
        if !seen.insert(pid) {
            continue;
        }
        for &(child, parent, size) in &rows {
            if child == pid {
                rss = rss.saturating_add(size);
            } else if parent == pid {
                pending.push(child);
            }
        }
    }
    (rss, seen.len())
}

/// One item needing the user, shown in the attention popover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttentionItemView {
    pub key: String,
    pub title: String,
    pub detail: String,
    /// Workspace path to open, or inbox entry index to select.
    pub workspace: Option<String>,
    pub inbox_index: Option<usize>,
}

impl State {
    fn toggle_status_panel(&mut self, overlay: NavOverlay) {
        if self.ws.nav.overlay == overlay {
            self.close_nav_overlay();
        } else {
            self.ws.nav.overlay = overlay;
        }
    }

    pub fn toggle_caffeinate_panel(&mut self) {
        self.toggle_status_panel(NavOverlay::Caffeinate);
    }

    pub fn toggle_accounts_panel(&mut self) {
        self.toggle_status_panel(NavOverlay::Accounts);
    }

    pub fn toggle_attention_panel(&mut self) {
        self.toggle_status_panel(NavOverlay::Attention);
    }

    pub fn toggle_ssh_panel(&mut self) {
        self.toggle_status_panel(NavOverlay::Ssh);
    }

    pub fn toggle_resources_panel(&mut self) {
        if self.ws.nav.overlay == NavOverlay::Resources {
            self.close_nav_overlay();
        } else {
            // Scenes and hermetic tests keep the seeded snapshot: only the live app reads `ps`.
            if self.ws.nav.live {
                self.refresh_resources();
                self.refresh_resource_usage();
            }
            self.ws.nav.overlay = NavOverlay::Resources;
        }
    }

    /// The current keep-awake mode of the settings.
    pub fn status_keepawake_mode(&self) -> KeepAwakeMode {
        self.attention.keepawake_mode
    }

    /// Whether the OS sleep assertion is held right now.
    pub fn status_keepawake_active(&self) -> bool {
        self.attention.keepawake_held()
    }

    /// Sets the mode and syncs the OS sleep assertion.
    pub fn status_set_keepawake_mode(&mut self, mode: KeepAwakeMode) {
        self.set_keepawake_mode(mode);
        self.close_nav_overlay();
    }

    /// Last resource snapshot (empty before `refresh_resources` ran).
    pub fn status_resources(&self) -> &ResourceSnapshot {
        &self.ws.nav.resources
    }

    /// Take a fresh resource snapshot of this process.
    pub fn refresh_resources(&mut self) {
        // Linux reads `/proc` in place; elsewhere `ps` runs on a worker and fills the number in.
        let rss_kib = if cfg!(target_os = "linux") {
            process_rss_kib()
        } else {
            self.ws.nav.resources.rss_kib
        };
        if !cfg!(target_os = "linux") {
            self.spawn_task("resources", process_rss_kib, |state, rss| {
                state.ws.nav.resources.rss_kib = rss;
            });
        }
        self.ws.nav.resources = ResourceSnapshot {
            rss_kib,
            sessions: self.chats.sessions.len(),
            agents: self.fleet.agents.len(),
            terminals: usize::from(self.terms.term.session.is_some()),
            tokens: self.chats.total_tokens,
            captured: Some(self.display_now_secs()),
        };
    }

    /// The per-terminal and per-worktree rows of the popover.
    #[must_use]
    pub fn status_resource_usage(&self) -> &ResourceUsage {
        &self.ws.nav.resource_usage
    }

    /// Shell pid and tab title of every running terminal, parked workspaces included.
    fn terminal_shells(&self) -> Vec<(u32, String)> {
        let parked = self
            .terms
            .parked_terminals
            .workspaces
            .values()
            .flat_map(|panes| panes.values());
        std::iter::once(&self.terms.term)
            .chain(self.terms.term_panes.values())
            .chain(parked)
            .flat_map(|pane| {
                std::iter::once((pane.session.as_ref(), pane.title.as_ref())).chain(
                    pane.tabs
                        .iter()
                        .map(|tab| (tab.session.as_ref(), tab.title.as_ref())),
                )
            })
            .filter_map(|(session, title)| {
                let pid = session?.process_id()?;
                let title = title
                    .cloned()
                    .unwrap_or_else(|| crate::i18n::tr("sidebar_home.resources.terminal"));
                Some((pid, title))
            })
            .collect()
    }

    /// Hang up the shell `pid`, only while it still belongs to one of our terminals.
    pub fn stop_terminal_process(&mut self, pid: u32) {
        if !self.terminal_shells().iter().any(|(own, _)| *own == pid) {
            return;
        }
        let pid_text = pid.to_string();
        self.spawn_task(
            "stop terminal",
            move || {
                if cfg!(windows) {
                    let _ = stdout_of("taskkill", &["/PID", &pid_text, "/T", "/F"]);
                } else {
                    let _ = stdout_of("kill", &["-HUP", &pid_text]);
                }
            },
            |state, ()| state.refresh_resource_usage(),
        );
    }

    fn refresh_resource_usage(&mut self) {
        let shells = self.terminal_shells();
        self.spawn_task(
            "terminal usage",
            move || {
                let table = stdout_of("ps", &["-axo", "pid=,ppid=,rss="]).unwrap_or_default();
                shells
                    .into_iter()
                    .map(|(pid, title)| {
                        let (rss_kib, processes) = tree_usage(&table, pid);
                        TerminalUsage {
                            pid,
                            title,
                            rss_kib,
                            processes,
                        }
                    })
                    .collect()
            },
            |state, terminals| state.ws.nav.resource_usage.terminals = terminals,
        );
        let worktrees: Vec<(String, String)> = self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .take(MAX_MEASURED_WORKTREES)
            .map(|row| (row.name, row.path))
            .collect();
        self.spawn_task(
            "worktree disk use",
            move || {
                let mut sizes: Vec<(String, u64)> = worktrees
                    .into_iter()
                    .filter_map(|(name, path)| {
                        let text = stdout_of("du", &["-sk", "--", &path])?;
                        Some((name, text.split_whitespace().next()?.parse().ok()?))
                    })
                    .collect();
                sizes.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
                sizes
            },
            |state, disk| state.ws.nav.resource_usage.disk = disk,
        );
    }

    /// Scene/test seed for the resource snapshot.
    pub fn seed_resources(&mut self, snapshot: ResourceSnapshot) {
        self.ws.nav.resources = snapshot;
    }

    /// Agents or notices that need the user right now.
    pub fn attention_items(&self) -> Vec<AttentionItemView> {
        let mut items = Vec::new();
        for entry in self.attention.inbox.iter().filter(|entry| !entry.read) {
            let index = self
                .attention
                .inbox
                .iter()
                .position(|candidate| candidate.id == entry.id)
                .unwrap_or(0);
            items.push(AttentionItemView {
                key: format!("attention.inbox.{index}"),
                title: entry.title.clone(),
                detail: entry.body.clone(),
                workspace: None,
                inbox_index: Some(index),
            });
        }
        for row in self
            .workspace_list_view()
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
        {
            // A pending approval listed above is this workspace's decision: count it once.
            let listed = self.attention.inbox.iter().any(|entry| {
                !entry.read
                    && entry.kind == "approval"
                    && self
                        .attention
                        .notify
                        .approval_entry_workspace(entry.id)
                        .map(|cwd| cwd.to_string_lossy().into_owned())
                        .or_else(|| {
                            crate::dashboard::agent_rows::parse_pane_target(&entry.session_id)
                                .map(|(workspace, _)| workspace.to_owned())
                        })
                        .is_some_and(|workspace| workspace == row.path)
            });
            if row.needs_you && !listed {
                items.push(AttentionItemView {
                    key: format!("attention.ws.{}", row.path),
                    title: row.name.clone(),
                    detail: crate::i18n::tr("shell.workspaces.needs_you"),
                    workspace: Some(row.path.clone()),
                    inbox_index: None,
                });
            }
        }
        items
    }

    pub fn attention_count(&self) -> usize {
        self.attention_items().len()
    }

    /// Open the item of the attention popover with `key`.
    pub fn attention_activate(&mut self, key: &str) {
        let Some(item) = self
            .attention_items()
            .into_iter()
            .find(|item| item.key == key)
        else {
            return;
        };
        self.close_nav_overlay();
        if let Some(index) = item.inbox_index {
            self.select_inbox_entry(index);
            self.open_inbox();
        } else if let Some(path) = item.workspace {
            self.open_workspace_row(&path);
        }
    }
}

/// Resident memory of this process in KiB: `/proc/self/statm` on Linux, `ps -o rss=` elsewhere
/// (blocking: call off the UI thread). 0 when unavailable.
fn process_rss_kib() -> u64 {
    #[cfg(target_os = "linux")]
    {
        // Second field of statm is resident pages; 4 KiB pages.
        std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|text| text.split_whitespace().nth(1)?.parse::<u64>().ok())
            .map_or(0, |pages| pages.saturating_mul(4))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let pid = std::process::id().to_string();
        let output = lumen_common::proc::command("ps")
            .args(["-o", "rss=", "-p", &pid])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        let Ok(output) = output else {
            return 0;
        };
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::tree_usage;

    #[test]
    fn tree_usage_sums_descendants_only() {
        let table = "  10 1 100\n 11 10 20\n 12 11 3\n 13 1 999\n";
        assert_eq!(tree_usage(table, 10), (123, 3));
    }
}
