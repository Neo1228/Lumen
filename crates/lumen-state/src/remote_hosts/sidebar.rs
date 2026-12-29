//! The sidebar's remote hosts section: one row per saved host and, when opened, the files of
//! its workspace. The sidebar plan and the view read the same rows, so their heights agree.

use super::{RemoteEntry, RemoteStatus};
use crate::State;

/// Most remote files listed under one host before the rest are counted.
const SIDEBAR_FILES: usize = 30;

/// One row of the section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteSidebarRow {
    Host {
        index: usize,
        label: String,
        address: String,
        status: RemoteStatus,
        /// Folder the host works in, when connected.
        folder: Option<String>,
        files_open: bool,
    },
    File {
        index: usize,
        entry: RemoteEntry,
    },
    /// Files past the cap.
    More {
        index: usize,
        count: usize,
    },
}

impl RemoteSidebarRow {
    /// Height in logical pixels.
    #[must_use]
    pub fn height(&self) -> f32 {
        match self {
            Self::Host { folder: None, .. } => 28.0,
            Self::Host { .. } => 44.0,
            Self::File { .. } | Self::More { .. } => 24.0,
        }
    }
}

impl State {
    /// Rows of the remote hosts section; empty without saved hosts.
    #[must_use]
    pub fn remote_sidebar_rows(&self) -> Vec<RemoteSidebarRow> {
        let mut rows = Vec::new();
        for (index, host) in self.remote_hosts().iter().enumerate() {
            let session = self.remote_session(index);
            let status = session.map_or(RemoteStatus::Disconnected, |session| session.status);
            let folder = session
                .filter(|session| session.status == RemoteStatus::Connected)
                .and_then(|session| session.workspace.as_deref())
                .map(super::short_path);
            let files_open =
                folder.is_some() && self.app.settings_ui.remote.files_open.contains(&index);
            rows.push(RemoteSidebarRow::Host {
                index,
                label: host.label.clone(),
                address: host.host.clone(),
                status,
                folder,
                files_open,
            });
            let Some(session) = session.filter(|_| files_open) else {
                continue;
            };
            let shown = SIDEBAR_FILES
                + self
                    .app
                    .settings_ui
                    .remote
                    .files_more
                    .get(&index)
                    .copied()
                    .unwrap_or(0);
            rows.extend(
                session
                    .tree
                    .iter()
                    .take(shown)
                    .map(|entry| RemoteSidebarRow::File {
                        index,
                        entry: entry.clone(),
                    }),
            );
            if session.tree.len() > shown {
                rows.push(RemoteSidebarRow::More {
                    index,
                    count: session.tree.len() - shown,
                });
            }
        }
        rows
    }

    /// Show the next batch of a host's files.
    pub fn remote_show_more_files(&mut self, index: usize) {
        *self
            .app
            .settings_ui
            .remote
            .files_more
            .entry(index)
            .or_default() += SIDEBAR_FILES;
        self.mark_dirty();
    }

    /// Show or hide the files of a connected host in the sidebar.
    pub fn remote_toggle_files(&mut self, index: usize) {
        if !self.app.settings_ui.remote.files_open.remove(&index) {
            self.app.settings_ui.remote.files_open.insert(index);
            if self
                .remote_session(index)
                .is_some_and(|session| session.tree.is_empty())
            {
                self.settings_remote_refresh_tree(index);
            }
        }
        self.mark_dirty();
    }
}
