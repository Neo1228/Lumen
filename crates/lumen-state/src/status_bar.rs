//! Status-bar popovers: keep-awake modes, account switching, attention items, SSH hosts and a
//! lightweight resource snapshot of this process.

use lumen_integrations::keepawake::KeepAwakeMode;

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
        if self.nav.overlay == overlay {
            self.close_nav_overlay();
        } else {
            self.nav.overlay = overlay;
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
        if self.nav.overlay == NavOverlay::Resources {
            self.close_nav_overlay();
        } else {
            // Scenes and hermetic tests keep the seeded snapshot: only the live app reads `ps`.
            if self.nav.live {
                self.refresh_resources();
            }
            self.nav.overlay = NavOverlay::Resources;
        }
    }

    /// The current keep-awake mode of the settings.
    pub fn status_keepawake_mode(&self) -> KeepAwakeMode {
        self.keepawake_mode
    }

    /// Whether the OS sleep assertion is held right now.
    pub fn status_keepawake_active(&self) -> bool {
        self.keepawake_guard
            .as_ref()
            .is_some_and(lumen_integrations::keepawake::KeepAwakeGuard::active)
    }

    /// Sets the mode and syncs the OS sleep assertion.
    pub fn status_set_keepawake_mode(&mut self, mode: KeepAwakeMode) {
        self.set_keepawake_mode(mode);
        self.close_nav_overlay();
    }

    /// Last resource snapshot (empty before `refresh_resources` ran).
    pub fn status_resources(&self) -> &ResourceSnapshot {
        &self.nav.resources
    }

    /// Take a fresh resource snapshot of this process.
    pub fn refresh_resources(&mut self) {
        // Linux reads `/proc` in place; elsewhere `ps` runs on a worker and fills the number in.
        let rss_kib = if cfg!(target_os = "linux") {
            process_rss_kib()
        } else {
            self.nav.resources.rss_kib
        };
        if !cfg!(target_os = "linux") {
            self.spawn_task("resources", process_rss_kib, |state, rss| {
                state.nav.resources.rss_kib = rss;
            });
        }
        self.nav.resources = ResourceSnapshot {
            rss_kib,
            sessions: self.sessions.len(),
            agents: self.agents.len(),
            terminals: usize::from(self.term.session.is_some()),
            tokens: self.total_tokens,
            captured: Some(self.display_now_secs()),
        };
    }

    /// Scene/test seed for the resource snapshot.
    pub fn seed_resources(&mut self, snapshot: ResourceSnapshot) {
        self.nav.resources = snapshot;
    }

    /// Agents or notices that need the user right now.
    pub fn attention_items(&self) -> Vec<AttentionItemView> {
        let mut items = Vec::new();
        for entry in self.inbox.iter().filter(|entry| !entry.read) {
            let index = self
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
            if row.needs_you {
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
        self.inbox.iter().filter(|entry| !entry.read).count()
            + self
                .workspace_list_view()
                .groups
                .iter()
                .flat_map(|group| group.rows.iter())
                .filter(|row| row.needs_you)
                .count()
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
        let output = std::process::Command::new("ps")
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
